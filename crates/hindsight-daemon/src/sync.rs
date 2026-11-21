//! Periodic sync to the server.
//!
//! Only per-minute totals and the latest hash-chain head leave the machine. Raw events
//! stay in the local SQLite database.

use std::time::Duration as StdDuration;

use anyhow::{bail, Context, Result};
use chrono::{Duration, Utc};
use hindsight_core::api::{SyncRequest, SyncResponse};
use hindsight_core::{attention, SCHEMA_VERSION};

use crate::config::{Config, Device};
use crate::db::Db;

pub const SYNC_INTERVAL: StdDuration = StdDuration::from_secs(5 * 60);

/// How far back each sync recomputes minute totals. The server keeps the larger value per
/// minute, so re-sending is idempotent and late events are picked up.
const LOOKBACK_HOURS: i64 = 48;

/// Seal pending events into the hash chain, then (if logged in) push totals + chain head.
pub async fn sync_once(
    db: &Db,
    cfg: &Config,
    client: &reqwest::Client,
) -> Result<Option<SyncResponse>> {
    db.seal_pending().context("sealing batch")?;

    let Some(device) = Device::load(cfg) else {
        tracing::debug!("not logged in; skipping sync (run `hindsight-daemon login`)");
        return Ok(None);
    };

    let now = Utc::now();
    let events = db.events_since(now - Duration::hours(LOOKBACK_HOURS))?;
    let buckets = attention::build_buckets(&events, &cfg.attention(), now);
    let head = db.chain_head()?;
    let req = SyncRequest {
        schema_version: SCHEMA_VERSION,
        buckets,
        chain_head: head.clone(),
    };

    let resp = client
        .post(format!("{}/api/v1/sync", device.server_url))
        .bearer_auth(&device.api_key)
        .json(&req)
        .send()
        .await
        .context("contacting server")?;
    if !resp.status().is_success() {
        bail!("server rejected sync: HTTP {}", resp.status());
    }
    let body: SyncResponse = resp.json().await.context("decoding sync response")?;

    if let Some(h) = head {
        db.mark_synced(h.seq)?;
    }
    db.kv_set_ms("last_sync_at", now)?;
    Ok(Some(body))
}

pub fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(StdDuration::from_secs(30))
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
            Ok(Some(r)) => tracing::info!(accepted = r.accepted_buckets, "synced"),
            Ok(None) => {}
            Err(e) => tracing::warn!("sync failed (will retry): {e:#}"),
        }
    }
}
