//! When should Byte (the desktop mascot) ask a question, and what?
//!
//! Byte only speaks while an agent is running and you have gone quiet for a while (see
//! [`ask_window`]): answering is a human signal, which is the whole point. It never speaks
//! while snoozed and asks at most once per quiet stretch.
//!
//! Byte's cadence is deliberately separate from the (much shorter) attention window, so it
//! doesn't pop up every time you glance away from the agent.

use chrono::{DateTime, Duration, Utc};
use hindsight_core::{Event, EventKind};

/// How long Byte's "are you still there?" window is. Byte asks shortly before it ends.
pub fn ask_window() -> Duration {
    Duration::minutes(5)
}

/// Everything the decision depends on, gathered by the caller.
#[derive(Debug, Clone)]
pub struct Context {
    pub now: DateTime<Utc>,
    pub window: Duration,
    pub last_human: Option<DateTime<Utc>>,
    pub run_active: bool,
    pub snoozed_until: Option<DateTime<Utc>>,
    pub last_asked: Option<DateTime<Utc>>,
}

/// An agent run is considered active when its latest activity is newer than the latest
/// `AgentRunFinished` and recent enough that it can still be credited.
pub fn run_active(events: &[Event], now: DateTime<Utc>, window: Duration) -> bool {
    let latest =
        |pred: fn(EventKind) -> bool| events.iter().filter(|e| pred(e.kind)).map(|e| e.ts).max();
    let activity = latest(|k| matches!(k, EventKind::AgentRunStarted | EventKind::ToolUsed));
    let finished = latest(|k| k == EventKind::AgentRunFinished);
    match activity {
        Some(a) => finished.is_none_or(|f| a > f) && now - a <= window * 2,
        None => false,
    }
}

pub fn last_human_signal(events: &[Event]) -> Option<DateTime<Utc>> {
    events
        .iter()
        .filter(|e| e.kind.is_human_signal())
        .map(|e| e.ts)
        .max()
}

/// Ask when the window has 2 minutes (or less) left but has not yet closed.
pub fn should_ask(ctx: &Context) -> bool {
    if ctx.snoozed_until.is_some_and(|s| s > ctx.now) || !ctx.run_active {
        return false;
    }
    let Some(last_human) = ctx.last_human else {
        return false;
    };
    let since = ctx.now - last_human;
    let lead = Duration::minutes(2).min(ctx.window / 2);
    if since < ctx.window - lead || since >= ctx.window {
        return false;
    }
    // At most one question per window.
    ctx.last_asked.is_none_or(|asked| asked < last_human)
}

const QUESTIONS: &[(&str, &str)] = &[
    ("What is the agent working on right now?", "nerd"),
    ("Anything you would change about the last result?", "nerd"),
    ("What are you hoping to ship in this session?", "wave"),
    ("Did the agent surprise you just now? How?", "happy"),
    ("What is the next thing you will check?", "nerd"),
    ("In a few words: what did you just decide?", "wave"),
];

/// Pick a question (round-robin by a persisted counter): `(text, mood)`.
pub fn pick_question(counter: u64) -> (&'static str, &'static str) {
    QUESTIONS[(counter % QUESTIONS.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use hindsight_core::Source;

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).unwrap()
    }
    fn ev(kind: EventKind, secs: i64) -> Event {
        Event::new(ts(secs), Source::ClaudeCode, kind)
    }
    fn ctx(now: i64, last_human: Option<i64>) -> Context {
        Context {
            now: ts(now),
            window: Duration::minutes(5),
            last_human: last_human.map(ts),
            run_active: true,
            snoozed_until: None,
            last_asked: None,
        }
    }

    #[test]
    fn asks_when_window_is_about_to_lapse() {
        assert!(!should_ask(&ctx(100, Some(0)))); // plenty of time left
        assert!(should_ask(&ctx(200, Some(0)))); // 3:20 in, 5:00 window -> 2 min lead = 3:00
        assert!(should_ask(&ctx(299, Some(0))));
        assert!(!should_ask(&ctx(300, Some(0)))); // window already closed
    }

    #[test]
    fn never_asks_without_a_run_or_a_human_signal() {
        let mut c = ctx(250, Some(0));
        c.run_active = false;
        assert!(!should_ask(&c));
        assert!(!should_ask(&ctx(250, None)));
    }

    #[test]
    fn respects_snooze() {
        let mut c = ctx(250, Some(0));
        c.snoozed_until = Some(ts(1000));
        assert!(!should_ask(&c));
        c.snoozed_until = Some(ts(100)); // already expired
        assert!(should_ask(&c));
    }

    #[test]
    fn asks_at_most_once_per_window() {
        let mut c = ctx(250, Some(0));
        c.last_asked = Some(ts(200));
        assert!(!should_ask(&c));
        // A new human signal at t=240 starts a new window; asking at 450 is allowed again.
        c.last_human = Some(ts(240));
        c.now = ts(450);
        assert!(should_ask(&c));
    }

    #[test]
    fn run_activity_detection() {
        let w = Duration::minutes(5);
        assert!(!run_active(&[], ts(10), w));
        let started = [ev(EventKind::AgentRunStarted, 0)];
        assert!(run_active(&started, ts(100), w));
        let finished = [
            ev(EventKind::AgentRunStarted, 0),
            ev(EventKind::AgentRunFinished, 50),
        ];
        assert!(!run_active(&finished, ts(100), w));
        let restarted = [
            ev(EventKind::AgentRunStarted, 0),
            ev(EventKind::AgentRunFinished, 50),
            ev(EventKind::ToolUsed, 60),
        ];
        assert!(run_active(&restarted, ts(100), w));
        // Stale: dangling run with no activity for > 2 windows.
        assert!(!run_active(&started, ts(100_000), w));
    }

    #[test]
    fn last_human_signal_ignores_agent_events() {
        let events = [
            ev(EventKind::PromptSubmitted, 5),
            ev(EventKind::ToolUsed, 99),
        ];
        assert_eq!(last_human_signal(&events), Some(ts(5)));
    }

    #[test]
    fn questions_cycle() {
        assert_eq!(pick_question(0), pick_question(QUESTIONS.len() as u64));
        assert_ne!(pick_question(0).0, pick_question(1).0);
    }
}
