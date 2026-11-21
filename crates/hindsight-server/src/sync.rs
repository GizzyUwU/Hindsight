//! `POST /api/v1/sync`: devices push per-minute totals plus their latest hash-chain head.
//!
//! The server never sees raw events. It records *when it received* each sync (server clock)
//! so submissions cannot be silently backdated.

use std::collections::{BTreeSet, HashMap};

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use hindsight_core::api::{SyncRequest, SyncResponse};
use hindsight_core::SCHEMA_VERSION;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::DeviceAuth;
use crate::error::{AppError, AppResult};
use crate::state::{AppState, SyncNotice};

const MAX_BUCKETS: usize = 5_000;
const MAX_AGE_DAYS: i64 = 400;

/// Create the monthly partitions covering the given dates (idempotent, retried once to
/// tolerate a concurrent creator).
pub async fn ensure_partitions_for_months(pool: &PgPool, days: &[NaiveDate]) -> anyhow::Result<()> {
    let months: BTreeSet<(i32, u32)> = days.iter().map(|d| (d.year(), d.month())).collect();
    for (year, month) in months {
        let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
            continue;
        };
        let mut result = Ok(());
        for _ in 0..2 {
            result = sqlx::query("SELECT ensure_minute_buckets_partition($1)")
                .bind(first)
                .execute(pool)
                .await
                .map(|_| ());
            if result.is_ok() {
                break;
            }
        }
        result?;
    }
    Ok(())
}

fn project_name(raw: Option<&str>) -> String {
    let name: String = raw
        .map(str::trim)
        .unwrap_or_default()
        .chars()
        .take(100)
        .collect();
    if name.is_empty() {
        "unknown".to_string()
    } else {
        name
    }
}

/// Validate a sync request. Returns a human-readable reason on failure.
pub fn validate(req: &SyncRequest, now: DateTime<Utc>) -> Result<(), String> {
    if req.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "unsupported schema_version {} (server speaks {SCHEMA_VERSION})",
            req.schema_version
        ));
    }
    if req.buckets.len() > MAX_BUCKETS {
        return Err(format!("too many buckets (max {MAX_BUCKETS})"));
    }
    let oldest = (now - Duration::days(MAX_AGE_DAYS)).timestamp();
    let newest = (now + Duration::hours(1)).timestamp();
    for b in &req.buckets {
        if b.minute % 60 != 0 {
            return Err("bucket minute must be aligned to 60 seconds".into());
        }
        if b.minute < oldest || b.minute > newest {
            return Err("bucket minute is outside the accepted range".into());
        }
        if b.human_s > 60 || b.ai_s > 60 || b.human_s + b.ai_s > 60 {
            return Err("a minute cannot hold more than 60 credited seconds".into());
        }
    }
    if let Some(h) = &req.chain_head {
        let ok_hash = h.hash.len() == 64
            && h.hash
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
        if !ok_hash {
            return Err("chain_head.hash must be 64 lowercase hex characters".into());
        }
        if h.seq == 0 || i64::try_from(h.seq).is_err() || i64::try_from(h.event_count).is_err() {
            return Err("chain_head.seq / event_count out of range".into());
        }
    }
    Ok(())
}

type BucketKey = (String, i64);

/// Collapse duplicate `(project, minute)` rows (keeping the larger value), because a single
/// `INSERT .. ON CONFLICT DO UPDATE` cannot touch the same row twice.
pub fn dedupe(req: &SyncRequest) -> HashMap<BucketKey, (u32, u32, u32)> {
    let mut map: HashMap<BucketKey, (u32, u32, u32)> = HashMap::new();
    for b in &req.buckets {
        let e = map
            .entry((project_name(b.project.as_deref()), b.minute))
            .or_default();
        e.0 = e.0.max(b.human_s);
        e.1 = e.1.max(b.ai_s);
        e.2 = e.2.max(b.checkins);
    }
    map
}

pub async fn sync(
    State(s): State<AppState>,
    auth: DeviceAuth,
    Json(req): Json<SyncRequest>,
) -> AppResult<Json<SyncResponse>> {
    validate(&req, Utc::now()).map_err(AppError::bad_request)?;
    let rows = dedupe(&req);

    // Partitions first, outside the transaction (DDL + concurrent creators).
    let days: Vec<NaiveDate> = rows
        .keys()
        .filter_map(|(_, minute)| DateTime::from_timestamp(*minute, 0))
        .map(|dt| dt.date_naive())
        .collect();
    ensure_partitions_for_months(&s.pool, &days).await?;

    let mut tx = s.pool.begin().await?;

    // Resolve project ids.
    let mut project_ids: HashMap<String, Uuid> = HashMap::new();
    for name in rows.keys().map(|(p, _)| p.clone()).collect::<BTreeSet<_>>() {
        let (id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO projects (user_id, name) VALUES ($1, $2)
             ON CONFLICT (user_id, name) DO UPDATE SET name = EXCLUDED.name
             RETURNING id",
        )
        .bind(auth.user_id)
        .bind(&name)
        .fetch_one(&mut *tx)
        .await?;
        project_ids.insert(name, id);
    }

    // Upsert minute buckets in one statement. GREATEST() keeps re-sent totals idempotent
    // and prevents a shorter lookback window from lowering previously credited time.
    if !rows.is_empty() {
        let (mut pids, mut minutes) = (Vec::new(), Vec::new());
        let (mut hs, mut ais, mut cs) = (Vec::new(), Vec::new(), Vec::new());
        for ((project, minute), (h, a, c)) in &rows {
            pids.push(project_ids[project]);
            minutes.push(*minute);
            hs.push(*h as i32);
            ais.push(*a as i32);
            cs.push(*c as i32);
        }
        sqlx::query(
            "INSERT INTO minute_buckets (user_id, device_id, project_id, minute, human_s, ai_s, checkins)
             SELECT $1, $2, t.p, to_timestamp(t.m::double precision), t.h::smallint, t.a::smallint, t.c::smallint
             FROM UNNEST($3::uuid[], $4::bigint[], $5::int[], $6::int[], $7::int[]) AS t(p, m, h, a, c)
             ON CONFLICT (user_id, device_id, project_id, minute) DO UPDATE SET
                 human_s = GREATEST(minute_buckets.human_s, EXCLUDED.human_s),
                 ai_s = GREATEST(minute_buckets.ai_s, EXCLUDED.ai_s),
                 checkins = GREATEST(minute_buckets.checkins, EXCLUDED.checkins),
                 received_at = now()",
        )
        .bind(auth.user_id)
        .bind(auth.device_id)
        .bind(&pids)
        .bind(&minutes)
        .bind(&hs)
        .bind(&ais)
        .bind(&cs)
        .execute(&mut *tx)
        .await?;
    }

    // Chain head: refuse a head that contradicts one we already recorded for that seq.
    if let Some(head) = &req.chain_head {
        let seq = head.seq as i64;
        let known: Option<(String,)> =
            sqlx::query_as("SELECT hash FROM chain_heads WHERE device_id = $1 AND seq = $2")
                .bind(auth.device_id)
                .bind(seq)
                .fetch_optional(&mut *tx)
                .await?;
        match known {
            Some((h,)) if h != head.hash => {
                return Err(AppError::conflict(
                    "chain head conflicts with a previously recorded head for this sequence",
                ));
            }
            Some(_) => {}
            None => {
                let (latest,): (Option<i64>,) =
                    sqlx::query_as("SELECT max(seq) FROM chain_heads WHERE device_id = $1")
                        .bind(auth.device_id)
                        .fetch_one(&mut *tx)
                        .await?;
                // An unknown seq older than the latest head is a stale replay: ignore it.
                if latest.is_none_or(|l| seq > l) {
                    sqlx::query(
                        "INSERT INTO chain_heads (device_id, seq, hash, event_count, last_event_ts)
                         VALUES ($1, $2, $3, $4, $5)",
                    )
                    .bind(auth.device_id)
                    .bind(seq)
                    .bind(&head.hash)
                    .bind(head.event_count as i64)
                    .bind(head.last_event_ts)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    }

    let (received_at,): (DateTime<Utc>,) =
        sqlx::query_as("SELECT now()").fetch_one(&mut *tx).await?;
    tx.commit().await?;

    let accepted = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    // Nobody listening is fine.
    let _ = s.events.send(SyncNotice {
        user_id: auth.user_id,
        kind: "sync",
        username: auth.username,
        buckets: accepted,
        received_at,
    });

    Ok(Json(SyncResponse {
        received_at,
        accepted_buckets: accepted,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hindsight_core::api::{ChainHead, MinuteBucket};

    fn bucket(minute: i64, h: u32, a: u32) -> MinuteBucket {
        MinuteBucket {
            minute,
            project: Some("p".into()),
            human_s: h,
            ai_s: a,
            checkins: 0,
        }
    }
    fn req(buckets: Vec<MinuteBucket>) -> SyncRequest {
        SyncRequest {
            schema_version: SCHEMA_VERSION,
            buckets,
            chain_head: None,
        }
    }
    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    #[test]
    fn accepts_a_normal_request() {
        let r = req(vec![bucket(1_799_999_940, 30, 30)]);
        assert_eq!(validate(&r, now()), Ok(()));
    }

    #[test]
    fn rejects_bad_buckets() {
        assert!(validate(&req(vec![bucket(1_799_999_941, 1, 1)]), now()).is_err()); // unaligned
        assert!(validate(&req(vec![bucket(1_799_999_940, 40, 40)]), now()).is_err()); // > 60s
        assert!(validate(&req(vec![bucket(1_799_999_940, 61, 0)]), now()).is_err());
        assert!(validate(&req(vec![bucket(0, 1, 1)]), now()).is_err()); // too old
        assert!(validate(&req(vec![bucket(1_800_100_020, 1, 1)]), now()).is_err());
        // future
    }

    #[test]
    fn rejects_wrong_schema_and_oversized_requests() {
        let mut r = req(vec![]);
        r.schema_version = 99;
        assert!(validate(&r, now()).is_err());
        let big = req((0..=MAX_BUCKETS as i64)
            .map(|i| bucket(1_799_000_000 + i * 60 - 40, 1, 0))
            .collect());
        assert!(validate(&big, now()).is_err());
    }

    #[test]
    fn validates_chain_head() {
        let mut r = req(vec![]);
        let head = |hash: &str, seq: u64| ChainHead {
            seq,
            hash: hash.into(),
            event_count: 1,
            last_event_ts: None,
        };
        r.chain_head = Some(head(&"a".repeat(64), 1));
        assert_eq!(validate(&r, now()), Ok(()));
        r.chain_head = Some(head(&"A".repeat(64), 1));
        assert!(validate(&r, now()).is_err());
        r.chain_head = Some(head("abc", 1));
        assert!(validate(&r, now()).is_err());
        r.chain_head = Some(head(&"a".repeat(64), 0));
        assert!(validate(&r, now()).is_err());
    }

    #[test]
    fn dedupe_keeps_the_larger_value_and_names_unknown_projects() {
        let mut b = bucket(60, 10, 5);
        let mut b2 = bucket(60, 20, 1);
        b.project = None;
        b2.project = Some("   ".into());
        let map = dedupe(&req(vec![b, b2]));
        assert_eq!(map.len(), 1);
        assert_eq!(map[&("unknown".to_string(), 60)], (20, 5, 0));
    }
}
