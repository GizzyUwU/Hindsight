//! Uploads to the server.
//!
//! Every [`SYNC_INTERVAL`] the daemon seals pending events into its hash chain and uploads
//! the batches the server doesn't have yet. The server checks that they link onto what it
//! already holds and computes all credited time itself: the daemon never reports totals.
//! Events contain no prompt text, code or file paths (see `hindsight_core::event`).

use std::time::Duration as StdDuration;

use anyhow::{bail, Context, Result};
use chrono::Utc;
use hindsight_core::api::{
    CreditRules, ServerHead, UploadRequest, UploadResponse, WireBatch, MAX_UPLOAD_BATCHES,
    UPLOAD_CHUNK_EVENTS,
};
use hindsight_core::attention::AttentionConfig;
use hindsight_core::{chain, SCHEMA_VERSION};
use serde::de::DeserializeOwned;

use crate::config::{Config, Device};
use crate::db::Db;

/// Once a minute, so the server (and any page built on it) is never more than a minute behind.
pub const SYNC_INTERVAL: StdDuration = StdDuration::from_secs(60);

/// Where the last rules the server sent are kept.
const RULES_KEY: &str = "credit_rules";

/// What one sync did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncOutcome {
    pub uploaded_batches: u32,
    pub uploaded_events: u32,
    /// The newest batch the server now holds.
    pub server_seq: u64,
}

/// The rules the server last said it credits time with (the defaults before the first
/// sync). The local estimate uses them so it matches the server.
pub fn stored_rules(db: &Db) -> CreditRules {
    db.kv_get(RULES_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

pub fn rules(db: &Db) -> AttentionConfig {
    stored_rules(db).attention()
}

fn save_rules(db: &Db, rules: CreditRules) -> Result<()> {
    db.kv_set(RULES_KEY, &serde_json::to_string(&rules)?)
}

/// Turn a response into `T`, or an error carrying the server's message.
async fn decode<T: DeserializeOwned>(resp: reqwest::Response, what: &str) -> Result<T> {
    let status = resp.status();
    if !status.is_success() {
        let msg = resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v["error"].as_str().map(String::from))
            .unwrap_or_default();
        bail!("server rejected {what}: HTTP {status} {msg}");
    }
    resp.json()
        .await
        .with_context(|| format!("decoding {what} response"))
}

/// Seal pending events into the hash chain, then (if logged in) upload what the server
/// doesn't have. Always makes at least one upload call, even with nothing new, so the
/// server can settle the last few minutes as time passes.
pub async fn sync_once(
    db: &Db,
    cfg: &Config,
    client: &reqwest::Client,
) -> Result<Option<SyncOutcome>> {
    db.seal_pending().context("sealing batch")?;

    let Some(device) = Device::load(cfg) else {
        tracing::debug!("not logged in; skipping sync (run `hindsight-daemon login`)");
        return Ok(None);
    };
    let base = format!("{}/api/v1/batches", device.server_url);

    let head: ServerHead = decode(
        client
            .get(format!("{base}/head"))
            .bearer_auth(&device.api_key)
            .send()
            .await
            .context("contacting server")?,
        "chain head request",
    )
    .await?;
    save_rules(db, head.rules)?;

    let local = db.chain_head()?.map_or(0, |h| h.seq);
    if head.seq > local {
        bail!(
            "the server holds {} batches from this computer but only {local} exist here; \
             was the local database replaced?",
            head.seq
        );
    }
    if head.seq > 0 {
        let ours = db.batch_hash(head.seq)?.map(|h| chain::to_hex(&h));
        if ours != head.hash {
            bail!(
                "batch {} on this computer differs from the one on the server",
                head.seq
            );
        }
    }

    let mut outcome = SyncOutcome {
        uploaded_batches: 0,
        uploaded_events: 0,
        server_seq: head.seq,
    };
    let mut posted = false;
    loop {
        let batches =
            db.batches_after(outcome.server_seq, UPLOAD_CHUNK_EVENTS, MAX_UPLOAD_BATCHES)?;
        if batches.is_empty() && posted {
            break;
        }
        posted = true;
        let last_seq = batches.last().map(|b| b.seq);
        let req = UploadRequest {
            schema_version: SCHEMA_VERSION,
            batches: batches.iter().map(WireBatch::from).collect(),
        };
        let resp: UploadResponse = decode(
            client
                .post(&base)
                .bearer_auth(&device.api_key)
                .json(&req)
                .send()
                .await
                .context("contacting server")?,
            "upload",
        )
        .await?;
        save_rules(db, resp.head.rules)?;
        outcome.uploaded_batches += resp.accepted_batches;
        outcome.uploaded_events += resp.accepted_events;
        outcome.server_seq = resp.head.seq;
        db.mark_synced(resp.head.seq)?;

        match last_seq {
            None => break,
            Some(seq) if resp.head.seq < seq => {
                bail!("server stopped at batch {} of {seq}", resp.head.seq)
            }
            Some(_) => {}
        }
    }
    db.kv_set_ms("last_sync_at", Utc::now())?;
    Ok(Some(outcome))
}

pub fn client() -> Result<reqwest::Client> {
    client_with_timeout(StdDuration::from_secs(60))
}

pub fn client_with_timeout(timeout: StdDuration) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(concat!("hindsight-daemon/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

/// Background loop: sync every [`SYNC_INTERVAL`], logging (not crashing) on failure.
pub async fn run_loop(db: Db, cfg: std::sync::Arc<Config>) {
    let client = match client() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("cannot build HTTP client: {e:#}");
            return;
        }
    };
    let mut ticker = tokio::time::interval(SYNC_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        match sync_once(&db, &cfg, &client).await {
            Ok(Some(r)) => tracing::info!(
                batches = r.uploaded_batches,
                events = r.uploaded_events,
                server_seq = r.server_seq,
                "synced"
            ),
            Ok(None) => {}
            Err(e) => tracing::warn!("sync failed (will retry): {e:#}"),
        }
    }
}
