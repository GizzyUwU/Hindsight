//! Daily recap computed from local events.

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Local, NaiveTime, TimeZone, Utc};
use hindsight_core::api::{Recap, RecapProject};
use hindsight_core::attention::{self, AttentionConfig, CreditKind};
use hindsight_core::{Event, EventKind};

use crate::db::Db;

/// Start of the current local day, in UTC.
pub fn local_day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let local = now.with_timezone(&Local);
    let midnight = local.date_naive().and_time(NaiveTime::MIN);
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .map_or(now - chrono::Duration::hours(24), |d| d.with_timezone(&Utc))
}

/// Compute the recap for `[day_start, now]`.
pub fn compute(
    events: &[Event],
    cfg: &AttentionConfig,
    day_start: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Recap {
    let mut per_project: BTreeMap<Option<String>, (u64, u64)> = BTreeMap::new();
    let (mut human, mut ai) = (0u64, 0u64);

    for iv in attention::credit(events, cfg, now) {
        // Clip to today so a run that straddles midnight is only counted from midnight.
        let start = iv.start.max(day_start);
        let end = iv.end.min(now);
        if end <= start {
            continue;
        }
        let secs = (end - start).num_seconds().max(0) as u64;
        let entry = per_project.entry(iv.project).or_default();
        match iv.kind {
            CreditKind::Human => {
                human += secs;
                entry.0 += secs;
            }
            CreditKind::AiAssisted => {
                ai += secs;
                entry.1 += secs;
            }
        }
    }

    let checkins = events
        .iter()
        .filter(|e| e.kind == EventKind::CheckinAnswered && e.ts >= day_start && e.ts <= now)
        .count() as u64;

    let mut projects: Vec<RecapProject> = per_project
        .into_iter()
        .map(|(project, (h, a))| RecapProject {
            project,
            human_seconds: h,
            ai_assisted_seconds: a,
        })
        .filter(|p| p.human_seconds + p.ai_assisted_seconds > 0)
        .collect();
    projects.sort_by_key(|p| std::cmp::Reverse(p.human_seconds + p.ai_assisted_seconds));

    Recap {
        date: day_start
            .with_timezone(&Local)
            .format("%Y-%m-%d")
            .to_string(),
        human_seconds: human,
        ai_assisted_seconds: ai,
        checkins,
        projects,
    }
}

/// Recap for today (local time) from the database.
pub fn today(db: &Db, cfg: &AttentionConfig, now: DateTime<Utc>) -> Result<Recap> {
    let day_start = local_day_start(now);
    // Pull in a little history so runs that began just before midnight are intact.
    let events = db.events_since(day_start - chrono::Duration::hours(2))?;
    Ok(compute(&events, cfg, day_start, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hindsight_core::Source;

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).unwrap()
    }
    fn ev(kind: EventKind, secs: i64, project: &str) -> Event {
        Event::new(ts(secs), Source::ClaudeCode, kind).with_project(Some(project.into()))
    }

    #[test]
    fn totals_and_projects() {
        let events = [
            ev(EventKind::PromptSubmitted, 1000, "a"),
            ev(EventKind::AgentRunStarted, 1000, "a"),
            ev(EventKind::CheckinAnswered, 1100, "a"),
            ev(EventKind::AgentRunFinished, 1400, "a"),
        ];
        let r = compute(&events, &AttentionConfig::default(), ts(0), ts(100_000));
        assert_eq!(r.human_seconds, 100);
        assert_eq!(r.ai_assisted_seconds, 300);
        assert_eq!(r.checkins, 1);
        assert_eq!(r.projects.len(), 1);
        assert_eq!(r.projects[0].project.as_deref(), Some("a"));
    }

    #[test]
    fn clips_to_the_start_of_the_day() {
        let events = [
            ev(EventKind::EditorActivity, 900, "a"),
            ev(EventKind::EditorActivity, 1100, "a"),
        ];
        let r = compute(&events, &AttentionConfig::default(), ts(1000), ts(100_000));
        assert_eq!(r.human_seconds, 100);
    }
}
