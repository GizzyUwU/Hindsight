//! Presence: turns the OS idle timer into `UserActive` events.
//!
//! Hooks only fire when Claude Code does something, so reading the agent's output, working
//! in another window or reviewing a diff in the editor would leave no trace and the time
//! would look unattended. Every [`SAMPLE_SECS`] seconds we ask the OS how long ago the last
//! keyboard or mouse input was. If there was input since the previous sample, we record a
//! `UserActive` event stamped at that input.
//!
//! **Privacy:** the only thing read is a duration since the last input. Which keys, which
//! app or which window never leaves the OS.
//!
//! Set `HINDSIGHT_PRESENCE=off` to disable it. Only Windows and macOS are supported; on
//! other platforms the sampler does nothing.

use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use hindsight_core::{Event, EventKind, Source};

use crate::api::PROJECT_LOOKBACK_MIN;
use crate::db::Db;

/// How often the idle timer is read.
pub const SAMPLE_SECS: u64 = 30;

/// Input older than this at sample time was already covered, or happened while the daemon
/// was not running, so it is not recorded.
const FRESH_SECS: u64 = SAMPLE_SECS + 15;

pub fn enabled() -> bool {
    !matches!(
        std::env::var("HINDSIGHT_PRESENCE").as_deref(),
        Ok("off" | "0" | "false")
    )
}

/// When the user last gave input, if it is new since `last_emitted` and recent enough.
fn new_input(
    now: DateTime<Utc>,
    idle: Duration,
    last_emitted: Option<DateTime<Utc>>,
) -> Option<DateTime<Utc>> {
    if idle > Duration::from_secs(FRESH_SECS) {
        return None;
    }
    let last_input = now - chrono::Duration::from_std(idle).ok()?;
    match last_emitted {
        Some(prev) if last_input <= prev => None,
        _ => Some(last_input),
    }
}

/// Record presence for one idle-timer sample. Returns the new "last emitted" time.
fn record(
    db: &Db,
    now: DateTime<Utc>,
    idle: Duration,
    last_emitted: Option<DateTime<Utc>>,
) -> Result<Option<DateTime<Utc>>> {
    let Some(at) = new_input(now, idle, last_emitted) else {
        return Ok(last_emitted);
    };
    let project = db.recent_project(now - chrono::Duration::minutes(PROJECT_LOOKBACK_MIN))?;
    db.insert_event(&Event::new(at, Source::Daemon, EventKind::UserActive).with_project(project))?;
    Ok(Some(at))
}

#[cfg(any(windows, target_os = "macos"))]
fn idle_time() -> Option<Duration> {
    let idle = user_idle::UserIdle::get_time().ok()?;
    Some(Duration::from_millis(
        u64::try_from(idle.as_milliseconds()).ok()?,
    ))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn idle_time() -> Option<Duration> {
    None
}

pub async fn run_loop(db: Db) {
    let mut tick = tokio::time::interval(Duration::from_secs(SAMPLE_SECS));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last: Option<DateTime<Utc>> = None;
    loop {
        tick.tick().await;
        let Some(idle) = idle_time() else { continue };
        match record(&db, Utc::now(), idle, last) {
            Ok(next) => last = next,
            Err(e) => tracing::warn!(error = %e, "recording presence failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).unwrap()
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn recent_input_is_stamped_when_it_happened() {
        assert_eq!(new_input(ts(1000), secs(4), None), Some(ts(996)));
    }

    #[test]
    fn a_long_idle_period_records_nothing() {
        assert_eq!(new_input(ts(1000), secs(600), None), None);
    }

    #[test]
    fn the_same_input_is_not_recorded_twice() {
        // Sampled 30s apart, but the last input was 40s before the first sample.
        let first = new_input(ts(1000), secs(40), None);
        assert_eq!(first, Some(ts(960)));
        assert_eq!(new_input(ts(1030), secs(70), first), None);
    }

    #[test]
    fn continuous_input_is_recorded_every_sample() {
        let a = new_input(ts(1000), secs(2), None);
        let b = new_input(ts(1030), secs(1), a);
        assert_eq!((a, b), (Some(ts(998)), Some(ts(1029))));
    }

    #[test]
    fn presence_takes_the_project_of_recent_work_and_does_not_extend_it() {
        let db = Db::open_in_memory().unwrap();
        let now = Utc::now();
        let mut work = Event::new(
            now - chrono::Duration::minutes(40),
            Source::ClaudeCode,
            EventKind::PromptSubmitted,
        );
        work.project = Some("old".into());
        db.insert_event(&work).unwrap();

        // 40 minutes after the last real project event, presence has no project to claim,
        // and its own events must not keep "old" alive afterwards.
        let last = record(&db, now, secs(1), None).unwrap();
        assert!(last.is_some());
        let evs = db.events_since(now - chrono::Duration::minutes(1)).unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, EventKind::UserActive);
        assert_eq!(evs[0].project, None);

        // Within the lookback it inherits the project.
        let db = Db::open_in_memory().unwrap();
        work.ts = now - chrono::Duration::minutes(5);
        work.id = uuid::Uuid::now_v7();
        db.insert_event(&work).unwrap();
        record(&db, now, secs(1), None).unwrap();
        let evs = db.events_since(now - chrono::Duration::minutes(1)).unwrap();
        assert_eq!(evs[0].project.as_deref(), Some("old"));
    }
}
