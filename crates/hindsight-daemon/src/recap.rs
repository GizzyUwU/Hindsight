//! Daily recap computed from local events.

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Local, NaiveTime, TimeZone, Utc};
use hindsight_core::api::{Recap, RecapProject};
use hindsight_core::attention::{self, AttentionConfig, CreditKind};
use hindsight_core::{Event, EventKind};

use crate::db::Db;

type TimeSpan = (DateTime<Utc>, DateTime<Utc>);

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
    let mut per_project: BTreeMap<Option<String>, (u64, u64, u64)> = BTreeMap::new();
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

    // Not paying attention: agent time outside every attention window, or overlapping the
    // agent you were watching. Spans from parallel sessions are unioned so two agents
    // running at once don't double the clock; each project gets its own union.
    let mut away_spans: BTreeMap<Option<String>, Vec<TimeSpan>> = BTreeMap::new();
    for run in attention::unattended_runs(events, cfg, now) {
        let (start, end) = (run.start.max(day_start), run.end.min(now));
        if end > start {
            away_spans
                .entry(run.project)
                .or_default()
                .push((start, end));
        }
    }
    let mut all_spans = Vec::new();
    for (project, spans) in away_spans {
        let secs = union_seconds(&spans);
        per_project.entry(project).or_default().2 = secs;
        all_spans.extend(spans);
    }
    let unattended = union_seconds(&all_spans);

    let checkins = events
        .iter()
        .filter(|e| e.kind == EventKind::CheckinAnswered && e.ts >= day_start && e.ts <= now)
        .count() as u64;

    let mut projects: Vec<RecapProject> = per_project
        .into_iter()
        .map(|(project, (h, a, u))| RecapProject {
            project,
            human_seconds: h,
            ai_assisted_seconds: a,
            unattended_seconds: u,
        })
        .filter(|p| p.human_seconds + p.ai_assisted_seconds + p.unattended_seconds > 0)
        .collect();
    // Order by counted time; unattended time doesn't earn a place at the top.
    projects.sort_by_key(|p| std::cmp::Reverse(p.human_seconds + p.ai_assisted_seconds));

    Recap {
        date: day_start
            .with_timezone(&Local)
            .format("%Y-%m-%d")
            .to_string(),
        human_seconds: human,
        ai_assisted_seconds: ai,
        unattended_seconds: unattended,
        checkins,
        projects,
    }
}

/// Total seconds covered by the union of `spans`.
fn union_seconds(spans: &[TimeSpan]) -> u64 {
    let mut sorted = spans.to_vec();
    sorted.sort();
    let mut total = 0i64;
    let mut cur: Option<TimeSpan> = None;
    for (s, e) in sorted {
        cur = match cur {
            Some((cs, ce)) if s <= ce => Some((cs, ce.max(e))),
            Some((cs, ce)) => {
                total += (ce - cs).num_seconds();
                Some((s, e))
            }
            None => Some((s, e)),
        };
    }
    if let Some((cs, ce)) = cur {
        total += (ce - cs).num_seconds();
    }
    total.max(0) as u64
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

    /// A round 300s window keeps the arithmetic readable.
    fn cfg() -> AttentionConfig {
        AttentionConfig::with_seconds(300)
    }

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
        let r = compute(&events, &cfg(), ts(0), ts(100_000));
        assert_eq!(r.human_seconds, 100);
        assert_eq!(r.ai_assisted_seconds, 300);
        // The whole run sat inside the attention window, so nothing was unattended.
        assert_eq!(r.unattended_seconds, 0);
        assert_eq!(r.checkins, 1);
        assert_eq!(r.projects.len(), 1);
        assert_eq!(r.projects[0].project.as_deref(), Some("a"));
    }

    #[test]
    fn unattended_is_agent_time_outside_the_window() {
        // You prompt, then walk away. The agent runs 1000s, but only the first
        // 300s are inside your attention window.
        let events = [
            ev(EventKind::PromptSubmitted, 1000, "a"),
            ev(EventKind::AgentRunStarted, 1000, "a"),
            ev(EventKind::AgentRunFinished, 2000, "a"),
        ];
        let r = compute(&events, &cfg(), ts(0), ts(100_000));
        assert_eq!(r.human_seconds, 0);
        assert_eq!(r.ai_assisted_seconds, 300);
        assert_eq!(r.unattended_seconds, 700);
        assert_eq!(r.projects[0].unattended_seconds, 700);
    }

    #[test]
    fn using_the_computer_while_an_agent_runs_is_effort_not_unattended() {
        // Prompt, then keep working elsewhere (presence every 30s) while the agent runs.
        let mut events = vec![
            ev(EventKind::PromptSubmitted, 1000, "a"),
            ev(EventKind::AgentRunStarted, 1000, "a"),
            ev(EventKind::AgentRunFinished, 2000, "a"),
        ];
        events.extend(
            (1030..=2000)
                .step_by(30)
                .map(|t| ev(EventKind::UserActive, t, "a")),
        );
        let r = compute(&events, &cfg(), ts(0), ts(100_000));
        assert_eq!(r.unattended_seconds, 0);
        assert_eq!(r.effort_seconds(), 1000);
        assert_eq!(r.total_seconds(), 1000);
    }

    #[test]
    fn leaving_the_computer_mid_run_starts_the_unattended_clock_after_the_window() {
        // Present until 1300, so attention lasts until 1600; the run ends at 2000.
        let mut events = vec![
            ev(EventKind::PromptSubmitted, 1000, "a"),
            ev(EventKind::AgentRunStarted, 1000, "a"),
            ev(EventKind::AgentRunFinished, 2000, "a"),
        ];
        events.extend(
            (1030..=1300)
                .step_by(30)
                .map(|t| ev(EventKind::UserActive, t, "a")),
        );
        let r = compute(&events, &cfg(), ts(0), ts(100_000));
        assert_eq!(r.unattended_seconds, 400);
        assert_eq!(r.effort_seconds(), 600);
        assert_eq!(r.total_seconds(), 1000);
    }

    #[test]
    fn parallel_sessions_do_not_double_the_unattended_clock() {
        // No human signal at all, so both 200s runs are entirely unattended.
        let mut a = ev(EventKind::AgentRunStarted, 1000, "a");
        a.meta.session_hash = Some("s1".into());
        let mut b = ev(EventKind::AgentRunStarted, 1000, "a");
        b.meta.session_hash = Some("s2".into());
        let mut fa = ev(EventKind::AgentRunFinished, 1200, "a");
        fa.meta.session_hash = Some("s1".into());
        let mut fb = ev(EventKind::AgentRunFinished, 1200, "a");
        fb.meta.session_hash = Some("s2".into());
        let r = compute(&[a, b, fa, fb], &cfg(), ts(0), ts(100_000));
        assert_eq!(r.unattended_seconds, 200);
        assert_eq!(r.ai_assisted_seconds, 0);
    }

    #[test]
    fn the_agent_you_are_not_watching_counts_as_unattended() {
        let with = |mut e: Event, s: &str| {
            e.meta.session_hash = Some(s.into());
            e
        };
        let mut events = vec![
            with(ev(EventKind::PromptSubmitted, 1000, "a"), "s1"),
            with(ev(EventKind::AgentRunStarted, 1000, "a"), "s1"),
            with(ev(EventKind::PromptSubmitted, 1010, "b"), "s2"),
            with(ev(EventKind::AgentRunStarted, 1010, "b"), "s2"),
            with(ev(EventKind::AgentRunFinished, 1200, "a"), "s1"),
            with(ev(EventKind::AgentRunFinished, 1200, "b"), "s2"),
        ];
        events.extend(
            (1030..=1200)
                .step_by(30)
                .map(|t| ev(EventKind::UserActive, t, "b")),
        );
        let r = compute(&events, &cfg(), ts(0), ts(100_000));
        // 200s of wall clock, all of it effort, none of it double counted.
        assert_eq!(r.effort_seconds(), 200);
        let a = r
            .projects
            .iter()
            .find(|p| p.project.as_deref() == Some("a"))
            .unwrap();
        // Agent "a" ran 1010..1200 while you were watching "b".
        assert_eq!(a.unattended_seconds, 190);
        assert_eq!(a.ai_assisted_seconds, 0);
    }

    #[test]
    fn clips_to_the_start_of_the_day() {
        let events = [
            ev(EventKind::EditorActivity, 900, "a"),
            ev(EventKind::EditorActivity, 1100, "a"),
        ];
        let r = compute(&events, &cfg(), ts(1000), ts(100_000));
        assert_eq!(r.human_seconds, 100);
    }
}
