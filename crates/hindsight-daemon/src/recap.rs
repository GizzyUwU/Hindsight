//! Today's recap.
//!
//! The server's number is the official one: it counts all of your devices with rules only
//! it controls. When it can't be reached (offline, not logged in) the daemon counts this
//! computer's events locally, with the last rules the server sent, and marks the result as
//! an estimate.

use std::sync::Mutex;
use std::time::{Duration as StdDuration, Instant};

use anyhow::{Context, Result};
use chrono::{DateTime, Local, NaiveTime, TimeZone, Utc};
use hindsight_core::api::Recap;

use crate::config::{Config, Device};
use crate::db::Db;
use crate::sync;

/// How long a fetched recap is reused before asking the server again.
const CACHE_TTL: StdDuration = StdDuration::from_secs(30);
/// Server requests made for the dashboard give up quickly and fall back to the estimate.
const SERVER_TIMEOUT: StdDuration = StdDuration::from_secs(5);

/// Start of the current local day, in UTC.
pub fn local_day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let local = now.with_timezone(&Local);
    let midnight = local.date_naive().and_time(NaiveTime::MIN);
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .map_or(now - chrono::Duration::hours(24), |d| d.with_timezone(&Utc))
}

fn local_date(day_start: DateTime<Utc>) -> String {
    day_start
        .with_timezone(&Local)
        .format("%Y-%m-%d")
        .to_string()
}

/// This computer's events only, counted locally with the server's last known rules.
pub fn estimate(db: &Db, now: DateTime<Utc>) -> Result<Recap> {
    let day_start = local_day_start(now);
    // Pull in a little history so runs that began just before midnight are intact.
    let events = db.events_since(day_start - chrono::Duration::hours(2))?;
    let mut r = hindsight_core::recap::compute(
        &events,
        &sync::rules(db),
        day_start,
        now,
        local_date(day_start),
    );
    r.estimated = true;
    Ok(r)
}

/// The server's recap for today (local midnight until now), across all your devices.
pub async fn official(
    device: &Device,
    client: &reqwest::Client,
    now: DateTime<Utc>,
) -> Result<Recap> {
    let day_start = local_day_start(now);
    let url = reqwest::Url::parse_with_params(
        &format!("{}/api/v1/recap", device.server_url),
        &[
            ("start", day_start.timestamp_millis().to_string()),
            ("date", local_date(day_start)),
        ],
    )
    .context("building recap URL")?;
    let resp = client
        .get(url)
        .bearer_auth(&device.api_key)
        .send()
        .await
        .context("contacting server")?;
    if !resp.status().is_success() {
        anyhow::bail!("server rejected recap request: HTTP {}", resp.status());
    }
    resp.json().await.context("decoding recap")
}

/// Today's recap for the dashboard and editor status bars, cached briefly.
pub struct Today {
    client: reqwest::Client,
    cache: Mutex<Option<(Instant, Recap)>>,
}

impl Today {
    pub fn new() -> Result<Self> {
        Ok(Today {
            client: sync::client_with_timeout(SERVER_TIMEOUT)?,
            cache: Mutex::new(None),
        })
    }

    /// Drop the cached recap (signed in or out, or just uploaded).
    pub fn invalidate(&self) {
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub async fn get(&self, db: &Db, cfg: &Config) -> Result<Recap> {
        let now = Utc::now();
        let today = local_date(local_day_start(now));
        if let Some((at, r)) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if at.elapsed() < CACHE_TTL && r.date == today {
                return Ok(r.clone());
            }
        }

        let recap = match Device::load(cfg) {
            None => estimate(db, now)?,
            Some(device) => {
                // Upload what's new first, so the server's number includes the last minutes.
                if let Err(e) = sync::sync_once(db, cfg, &self.client).await {
                    tracing::debug!("sync before recap failed: {e:#}");
                }
                match official(&device, &self.client, now).await {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::debug!("server recap unavailable, estimating locally: {e:#}");
                        estimate(db, now)?
                    }
                }
            }
        };
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), recap.clone()));
        Ok(recap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hindsight_core::{Event, EventKind, Source};

    #[test]
    fn the_estimate_is_marked_and_uses_the_stored_rules() {
        let db = Db::open_in_memory().unwrap();
        // Noon today, so the test never straddles local midnight.
        let now = local_day_start(Utc::now()) + chrono::Duration::hours(12);
        // Input in the agent app, then an edit 25s later: Hands-on under the default 35s
        // window, and near a contribution (the edit).
        let at = |secs| now - chrono::Duration::seconds(secs);
        let input = Event::new(at(35), Source::Daemon, EventKind::UserActive);
        let edit = Event::new(at(10), Source::Editor, EventKind::EditorActivity);
        db.insert_event(&input).unwrap();
        db.insert_event(&edit).unwrap();
        let r = estimate(&db, now).unwrap();
        assert!(r.estimated);
        assert_eq!(r.human_seconds, 25);

        // A server that credits with a 20s window makes the same gap not count.
        db.kv_set("credit_rules", r#"{"window_s":20,"confirm_s":15}"#)
            .unwrap();
        assert_eq!(estimate(&db, now).unwrap().human_seconds, 0);

        // Presence alone, far from any contribution, only counts if the server says so.
        let db = Db::open_in_memory().unwrap();
        for secs in [2_000, 1_960] {
            let e = Event::new(at(secs), Source::Daemon, EventKind::UserActive);
            db.insert_event(&e).unwrap();
        }
        assert_eq!(estimate(&db, now).unwrap().human_seconds, 0);
        db.kv_set(
            "credit_rules",
            r#"{"window_s":45,"confirm_s":30,"contribution_s":0}"#,
        )
        .unwrap();
        assert_eq!(estimate(&db, now).unwrap().human_seconds, 40);
    }

    #[tokio::test]
    async fn without_a_login_the_recap_is_an_estimate() {
        let db = Db::open_in_memory().unwrap();
        let cfg = Config {
            data_dir: std::env::temp_dir()
                .join(format!("hindsight-recap-{}", uuid::Uuid::now_v7())),
            port: 0,
            server_url: "http://localhost".into(),
        };
        let r = Today::new().unwrap().get(&db, &cfg).await.unwrap();
        assert!(r.estimated);
    }
}
