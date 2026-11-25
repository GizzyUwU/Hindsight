//! Device uploads: `GET /api/v1/batches/head` and `POST /api/v1/batches`.
//!
//! Each device keeps a hash chain of event batches (`hindsight_core::chain`). The server
//! stores a batch only if it links onto the newest batch it already holds and its hash
//! matches its events, so history can't be rewritten once uploaded. Every batch is stamped
//! with the server clock on receipt. After storing, the affected time is recomputed from
//! the events (see [`crate::credit`]); clients never report totals.

use std::collections::HashSet;

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use hindsight_core::api::{
    ServerHead, UploadRequest, UploadResponse, MAX_UPLOAD_BATCHES, MAX_UPLOAD_EVENTS,
};
use hindsight_core::chain::{self, Batch, ChainError, Hash, GENESIS};
use hindsight_core::event::{Event, EventKind, Source};
use hindsight_core::rollup::RECOMPUTE_DAYS;
use hindsight_core::SCHEMA_VERSION;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::auth::DeviceAuth;
use crate::credit;
use crate::error::{AppError, AppResult};
use crate::rollups;
use crate::state::{AppState, SyncNotice};

/// Events stamped further in the future than this are rejected (a clock that far off, or a
/// forged timestamp). Rejecting stops the chain, so the margin is generous.
const MAX_CLOCK_AHEAD: Duration = Duration::days(1);

/// Upper bounds for the free-form strings an event may carry. Real events are far below.
const MAX_PROJECT_LEN: usize = 512;
const MAX_SHORT_LEN: usize = 128;

/// No Hindsight client existed before 2026-01-01 UTC, so an older event is forged. Without
/// this floor, one event dated 1970 would make the server recompute 56 years of days.
pub const EARLIEST_EVENT_MS: i64 = 1_767_225_600_000;

/// Ceilings for the numbers an event carries. Real values are orders of magnitude below:
/// they are here so forged counts can't overflow the sums behind stats and costs.
const MAX_RUN_TOKENS: u64 = 10_000_000_000;
const MAX_LINES: u32 = 100_000_000;
const MAX_TEXT_LEN: u32 = 10_000_000;
const MAX_DURATION_MS: u64 = 7 * 24 * 3_600_000;

/// Numbers no real client sends: out-of-range counts, or token counts on anything but the
/// finished run they describe.
fn check_numbers(e: &Event) -> Result<(), &'static str> {
    let m = &e.meta;
    if m.typed_permille.is_some_and(|p| p > 1000) {
        return Err("typed_permille is over 1000");
    }
    if m.text_len.is_some_and(|n| n > MAX_TEXT_LEN) {
        return Err("text_len is out of range");
    }
    if m.duration_ms.is_some_and(|n| n > MAX_DURATION_MS) {
        return Err("duration_ms is out of range");
    }
    let lines = [
        m.lines_added,
        m.lines_removed,
        m.files_changed,
        m.agent_lines,
        m.own_lines,
        m.typed_lines,
    ];
    if lines.into_iter().flatten().any(|n| n > MAX_LINES) {
        return Err("a line or file count is out of range");
    }
    let tokens = [
        m.input_tokens,
        m.output_tokens,
        m.cache_read_tokens,
        m.cache_write_tokens,
    ];
    if tokens.iter().any(Option::is_some) && e.kind != EventKind::AgentRunFinished {
        return Err("token counts may only be on a finished agent run");
    }
    if tokens.into_iter().flatten().any(|n| n > MAX_RUN_TOKENS) {
        return Err("a token count is out of range");
    }
    Ok(())
}

/// Check one event's shape. Unknown fields were already rejected while parsing.
///
/// Everything here is something no genuine client produces, so the whole upload is refused
/// (and the device's chain stops until it is fixed).
pub fn validate_event(e: &Event, now: DateTime<Utc>) -> Result<(), String> {
    if e.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "event {} has schema_version {} (server speaks {SCHEMA_VERSION})",
            e.id, e.schema_version
        ));
    }
    if e.ts > now + MAX_CLOCK_AHEAD {
        return Err(format!("event {} is dated in the future", e.id));
    }
    if e.ts.timestamp_millis() < EARLIEST_EVENT_MS {
        return Err(format!("event {} is dated before Hindsight existed", e.id));
    }
    e.check_text()
        .map_err(|why| format!("event {}: {why}", e.id))?;
    check_numbers(e).map_err(|why| format!("event {}: {why}", e.id))?;
    let too_long = |v: &Option<String>, max: usize| v.as_ref().is_some_and(|s| s.len() > max);
    let m = &e.meta;
    if too_long(&e.project, MAX_PROJECT_LEN)
        || too_long(&m.tool_name, MAX_SHORT_LEN)
        || too_long(&m.language, MAX_SHORT_LEN)
        || too_long(&m.content_hash, MAX_SHORT_LEN)
        || too_long(&m.session_hash, MAX_SHORT_LEN)
        || too_long(&m.entity_hash, MAX_SHORT_LEN)
        || matches!(&e.source, Source::Other(s) if s.len() > MAX_SHORT_LEN)
    {
        return Err(format!("event {} has an oversized field", e.id));
    }
    Ok(())
}

/// Check the request as a whole and decode the batches. No database access.
pub fn validate(req: UploadRequest, now: DateTime<Utc>) -> Result<Vec<Batch>, String> {
    if req.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "unsupported schema_version {} (server speaks {SCHEMA_VERSION})",
            req.schema_version
        ));
    }
    if req.batches.len() > MAX_UPLOAD_BATCHES {
        return Err(format!("too many batches (max {MAX_UPLOAD_BATCHES})"));
    }
    let total: usize = req.batches.iter().map(|b| b.events.len()).sum();
    if total > MAX_UPLOAD_EVENTS {
        return Err(format!("too many events (max {MAX_UPLOAD_EVENTS})"));
    }
    if req.batches.windows(2).any(|w| w[1].seq != w[0].seq + 1) {
        return Err("batches must be consecutive and in order".into());
    }
    let mut ids = HashSet::with_capacity(total);
    let mut out = Vec::with_capacity(req.batches.len());
    for wire in req.batches {
        if wire.seq == 0 || i64::try_from(wire.seq).is_err() {
            return Err("batch seq out of range".into());
        }
        for e in &wire.events {
            validate_event(e, now)?;
            if !ids.insert(e.id) {
                return Err(format!("event {} appears twice", e.id));
            }
        }
        out.push(
            wire.decode()
                .map_err(|_| "batch hashes must be 64 hex characters".to_string())?,
        );
    }
    Ok(out)
}

/// The newest stored batch of a device, or `(0, GENESIS)`.
async fn current_head(conn: &mut sqlx::PgConnection, device_id: Uuid) -> AppResult<(u64, Hash)> {
    let row: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT seq, hash FROM chain_batches WHERE device_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(device_id)
    .fetch_optional(conn)
    .await?;
    match row {
        None => Ok((0, GENESIS)),
        Some((seq, hash)) => Ok((
            seq as u64,
            Hash::try_from(hash).map_err(|_| AppError::internal("corrupt stored hash"))?,
        )),
    }
}

fn server_head(s: &AppState, (seq, hash): (u64, Hash)) -> ServerHead {
    ServerHead {
        seq,
        hash: (seq > 0).then(|| chain::to_hex(&hash)),
        rules: s.cfg.rules(),
    }
}

pub async fn head(State(s): State<AppState>, auth: DeviceAuth) -> AppResult<Json<ServerHead>> {
    let mut conn = s.pool.acquire().await?;
    let head = current_head(&mut conn, auth.device_id).await?;
    Ok(Json(server_head(&s, head)))
}

fn chain_error(e: ChainError, expected: u64) -> AppError {
    match e {
        ChainError::BadSeq { seq } => AppError::conflict(format!(
            "batch {seq} does not follow the server's head; expected batch {expected}"
        )),
        ChainError::BrokenLink { seq } => AppError::conflict(format!(
            "batch {seq} does not link onto the batch the server already has"
        )),
        ChainError::BadHash { seq } => {
            AppError::bad_request(format!("batch {seq}: hash does not match its events"))
        }
        ChainError::BadHex => AppError::bad_request("invalid hash"),
    }
}

/// Store the batches that extend the chain. Returns the new ones.
async fn append(
    tx: &mut Transaction<'_, Postgres>,
    auth: &DeviceAuth,
    batches: Vec<Batch>,
) -> AppResult<(Vec<Batch>, (u64, Hash))> {
    // One upload per device at a time, so two retries can't both append batch N.
    sqlx::query("SELECT 1 FROM devices WHERE id = $1 FOR UPDATE")
        .bind(auth.device_id)
        .execute(&mut **tx)
        .await?;
    let (mut seq, mut hash) = current_head(tx, auth.device_id).await?;

    let mut fresh = Vec::new();
    for b in batches {
        if b.seq <= seq {
            // A retry of something we already have: fine if it is the same batch.
            let (stored,): (Vec<u8>,) =
                sqlx::query_as("SELECT hash FROM chain_batches WHERE device_id = $1 AND seq = $2")
                    .bind(auth.device_id)
                    .bind(b.seq as i64)
                    .fetch_one(&mut **tx)
                    .await?;
            if stored != b.hash {
                return Err(AppError::conflict(format!(
                    "batch {} differs from the one already uploaded",
                    b.seq
                )));
            }
            continue;
        }
        chain::verify_link(seq, &hash, &b).map_err(|e| chain_error(e, seq + 1))?;
        (seq, hash) = (b.seq, b.hash);
        fresh.push(b);
    }

    for b in &fresh {
        sqlx::query(
            "INSERT INTO chain_batches (device_id, seq, prev_hash, hash, event_count)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(auth.device_id)
        .bind(b.seq as i64)
        .bind(b.prev_hash.to_vec())
        .bind(b.hash.to_vec())
        .bind(b.events.len() as i32)
        .execute(&mut **tx)
        .await?;
    }

    let (mut ids, mut seqs, mut idxs, mut tss, mut bodies) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for b in &fresh {
        for (i, e) in b.events.iter().enumerate() {
            ids.push(e.id);
            seqs.push(b.seq as i64);
            idxs.push(i as i32);
            tss.push(e.ts);
            bodies.push(serde_json::to_string(e).map_err(AppError::internal)?);
        }
    }
    if !ids.is_empty() {
        let inserted = sqlx::query(
            "INSERT INTO events (device_id, id, user_id, batch_seq, idx, ts, body)
             SELECT $1, t.id, $2, t.seq, t.idx, t.ts, t.body::jsonb
             FROM UNNEST($3::uuid[], $4::bigint[], $5::int[], $6::timestamptz[], $7::text[])
                  AS t(id, seq, idx, ts, body)
             ON CONFLICT (device_id, id) DO NOTHING",
        )
        .bind(auth.device_id)
        .bind(auth.user_id)
        .bind(&ids)
        .bind(&seqs)
        .bind(&idxs)
        .bind(&tss)
        .bind(&bodies)
        .execute(&mut **tx)
        .await?
        .rows_affected();
        if inserted != ids.len() as u64 {
            return Err(AppError::conflict(
                "an event in this upload was already uploaded in an earlier batch",
            ));
        }
    }
    Ok((fresh, (seq, hash)))
}

pub async fn upload(
    State(s): State<AppState>,
    auth: DeviceAuth,
    Json(req): Json<UploadRequest>,
) -> AppResult<Json<UploadResponse>> {
    let batches = validate(req, Utc::now()).map_err(AppError::bad_request)?;

    let mut tx = s.pool.begin().await?;
    let (fresh, head) = append(&mut tx, &auth, batches).await?;
    let (received_at,): (DateTime<Utc>,) =
        sqlx::query_as("SELECT now()").fetch_one(&mut *tx).await?;
    tx.commit().await?;

    let accepted_events: usize = fresh.iter().map(|b| b.events.len()).sum();
    // Old events (an offline stretch, or a whole history re-uploaded after logging in again)
    // can change days the rollup cache already holds as finished.
    let oldest = fresh.iter().flat_map(|b| &b.events).map(|e| e.ts).min();
    if oldest.is_some_and(|t| t < received_at - Duration::days(RECOMPUTE_DAYS)) {
        rollups::forget_user(&s.pool, auth.user_id).await?;
    }
    // Recompute around the new events, and the last few minutes even when nothing is new:
    // runs that went quiet close and pending Watching settles as time passes.
    let ranges = credit::affected_ranges(fresh.iter().flat_map(|b| &b.events), received_at);
    credit::recompute(
        &s.pool,
        auth.user_id,
        &ranges,
        &s.cfg.attention(),
        received_at,
    )
    .await?;

    let accepted_events = u32::try_from(accepted_events).unwrap_or(u32::MAX);
    if accepted_events > 0 {
        // Nobody listening is fine.
        let _ = s.events.send(SyncNotice {
            user_id: auth.user_id,
            kind: "sync",
            username: auth.username,
            events: accepted_events,
            received_at,
        });
    }

    Ok(Json(UploadResponse {
        received_at,
        head: server_head(&s, head),
        accepted_batches: u32::try_from(fresh.len()).unwrap_or(u32::MAX),
        accepted_events,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hindsight_core::api::WireBatch;
    use hindsight_core::event::EventKind;

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }
    fn ev(secs: i64) -> Event {
        Event::new(
            DateTime::from_timestamp(secs, 0).unwrap(),
            Source::ClaudeCode,
            EventKind::UserActive,
        )
    }
    fn chain_of(n: u64) -> Vec<WireBatch> {
        let mut prev = GENESIS;
        (1..=n)
            .map(|seq| {
                let b = Batch::seal(seq, prev, vec![ev(1_799_999_000 + seq as i64)]);
                prev = b.hash;
                WireBatch::from(&b)
            })
            .collect()
    }
    fn req(batches: Vec<WireBatch>) -> UploadRequest {
        UploadRequest {
            schema_version: SCHEMA_VERSION,
            batches,
        }
    }

    #[test]
    fn accepts_a_normal_upload() {
        let out = validate(req(chain_of(3)), now()).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(chain::verify_chain(&out), Ok(()));
    }

    #[test]
    fn an_empty_upload_is_fine() {
        assert!(validate(req(vec![]), now()).unwrap().is_empty());
    }

    #[test]
    fn rejects_wrong_schema() {
        let mut r = req(chain_of(1));
        r.schema_version = 99;
        assert!(validate(r, now()).is_err());

        let mut b = chain_of(1);
        b[0].events[0].schema_version = 99;
        assert!(validate(req(b), now()).is_err());
    }

    #[test]
    fn rejects_out_of_order_batches() {
        let mut b = chain_of(3);
        b.swap(1, 2);
        assert!(validate(req(b), now()).is_err());
    }

    #[test]
    fn rejects_bad_hex() {
        let mut b = chain_of(1);
        b[0].hash = "nope".into();
        assert!(validate(req(b), now()).is_err());
    }

    #[test]
    fn rejects_future_events_and_duplicates() {
        let future = Batch::seal(1, GENESIS, vec![ev(1_800_000_000 + 2 * 86_400)]);
        assert!(validate(req(vec![WireBatch::from(&future)]), now()).is_err());

        let e = ev(1_799_999_000);
        let twice = Batch::seal(1, GENESIS, vec![e.clone(), e]);
        assert!(validate(req(vec![WireBatch::from(&twice)]), now()).is_err());
    }

    #[test]
    fn rejects_oversized_fields() {
        let mut e = ev(1_799_999_000);
        e.project = Some("x".repeat(MAX_PROJECT_LEN + 1));
        assert!(validate_event(&e, now()).is_err());
        e.project = Some("hindsight".into());
        e.meta.tool_name = Some("x".repeat(MAX_SHORT_LEN + 1));
        assert!(validate_event(&e, now()).is_err());
    }

    #[test]
    fn rejects_events_from_before_hindsight_existed() {
        let mut e = ev(0);
        assert!(validate_event(&e, now()).is_err());
        e.ts = DateTime::from_timestamp_millis(EARLIEST_EVENT_MS).unwrap();
        assert_eq!(validate_event(&e, now()), Ok(()));
    }

    #[test]
    fn rejects_numbers_no_client_sends() {
        let base = ev(1_799_999_000);
        let check = |f: &dyn Fn(&mut Event)| {
            let mut e = base.clone();
            f(&mut e);
            validate_event(&e, now())
        };
        assert!(check(&|e| e.meta.typed_permille = Some(1001)).is_err());
        assert!(check(&|e| e.meta.text_len = Some(MAX_TEXT_LEN + 1)).is_err());
        assert!(check(&|e| e.meta.duration_ms = Some(u64::MAX)).is_err());
        assert!(check(&|e| e.meta.lines_added = Some(u32::MAX)).is_err());
        // Tokens belong on a finished run, and only in sane amounts.
        assert!(check(&|e| e.meta.output_tokens = Some(100)).is_err());
        let finished = |e: &mut Event| {
            e.kind = EventKind::AgentRunFinished;
            e.meta.output_tokens = Some(2_000);
            e.meta.cache_read_tokens = Some(40_000_000);
        };
        assert_eq!(check(&finished), Ok(()));
        assert!(check(&|e| {
            finished(e);
            e.meta.input_tokens = Some(u64::MAX);
        })
        .is_err());
        // Real values pass.
        assert_eq!(
            check(&|e| {
                e.meta.typed_permille = Some(1000);
                e.meta.text_len = Some(5_000);
                e.meta.duration_ms = Some(90_000);
            }),
            Ok(())
        );
    }

    #[test]
    fn rejects_oversized_uploads() {
        let many = chain_of(MAX_UPLOAD_BATCHES as u64 + 1);
        assert!(validate(req(many), now()).is_err());
    }
}
