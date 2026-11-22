//! When should Byte (the desktop mascot) ask a question, and what?
//!
//! Byte only speaks while an agent is running and you haven't *contributed* for a while: no
//! prompt, edit, review or answer, only scrolling or nothing at all. Time only counts near a
//! contribution (see `hindsight_core::attention`), so Byte asks shortly before that runs
//! out: answering is a contribution, which is the whole point. Someone following the agent
//! can say what it's doing; someone who isn't, can't. It never speaks while snoozed and asks
//! at most once per quiet stretch. A quick reply ("continue") only keeps time counting for a
//! minute, so Byte asks soon after one.
//!
//! Byte's cadence is deliberately separate from the (much shorter) attention window, so it
//! doesn't pop up every time you glance away from the agent.

use chrono::{DateTime, Duration, Utc};
use hindsight_core::attention::contribution_reach;
use hindsight_core::{Event, EventKind};

/// How long Byte waits after your last contribution when the server's rules don't limit
/// time to contributions. Byte asks shortly before it ends.
pub fn ask_window() -> Duration {
    Duration::minutes(5)
}

/// Everything the decision depends on, gathered by the caller.
#[derive(Debug, Clone)]
pub struct Context {
    pub now: DateTime<Utc>,
    pub credit: Option<Credit>,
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

/// How long your contributions keep time counting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Credit {
    /// When you last did something to the work. Byte asks at most once after each.
    pub last: DateTime<Utc>,
    /// When time stops counting: the end of the contribution that reaches furthest.
    pub until: DateTime<Utc>,
    /// How far that contribution reaches.
    pub reach: Duration,
}

/// Your credit from `events`, contributions reaching at most `window` (see
/// [`contribution_reach`]). Scrolling or moving the mouse doesn't count.
pub fn credit(events: &[Event], window: Duration) -> Option<Credit> {
    let mut out: Option<Credit> = None;
    for e in events {
        let Some(reach) = contribution_reach(e, window) else {
            continue;
        };
        let until = e.ts + reach;
        let c = out.get_or_insert(Credit {
            last: e.ts,
            until,
            reach,
        });
        c.last = c.last.max(e.ts);
        if until > c.until {
            c.until = until;
            c.reach = reach;
        }
    }
    out
}

/// Ask when time has 2 minutes (or half its reach, if less) left but hasn't stopped
/// counting yet.
pub fn should_ask(ctx: &Context) -> bool {
    if ctx.snoozed_until.is_some_and(|s| s > ctx.now) || !ctx.run_active {
        return false;
    }
    let Some(c) = ctx.credit else {
        return false;
    };
    let left = c.until - ctx.now;
    let lead = Duration::minutes(2).min(c.reach / 2);
    if left <= Duration::zero() || left > lead {
        return false;
    }
    // At most one question per contribution.
    ctx.last_asked.is_none_or(|asked| asked < c.last)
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
    /// A contribution at `last` reaching the full 5 minutes.
    fn full(last: i64) -> Credit {
        Credit {
            last: ts(last),
            until: ts(last + 300),
            reach: Duration::minutes(5),
        }
    }
    fn ctx(now: i64, last_contribution: Option<i64>) -> Context {
        Context {
            now: ts(now),
            credit: last_contribution.map(full),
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
        // A new contribution at t=240 starts a new window; asking at 450 is allowed again.
        c.credit = Some(full(240));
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
    fn credit_ignores_agent_events_and_mere_presence() {
        let events = [
            ev(EventKind::PromptSubmitted, 5),
            ev(EventKind::ToolUsed, 99),
            ev(EventKind::UserActive, 120),
        ];
        assert_eq!(credit(&events, Duration::minutes(5)), Some(full(5)));
        assert_eq!(credit(&events[1..], Duration::minutes(5)), None);
    }

    fn prompt(secs: i64, len: u32) -> Event {
        let mut e = ev(EventKind::PromptSubmitted, secs);
        e.meta.text_len = Some(len);
        e
    }

    #[test]
    fn asks_soon_after_a_quick_reply() {
        // "continue" at 0 keeps time counting for a minute: Byte asks in its last 30s.
        let c = credit(&[prompt(0, 8)], Duration::minutes(5));
        let at = |now: i64| {
            should_ask(&Context {
                now: ts(now),
                credit: c,
                ..ctx(0, None)
            })
        };
        assert!(!at(20));
        assert!(at(30));
        assert!(at(59));
        assert!(!at(60));
    }

    #[test]
    fn a_quick_reply_does_not_cut_a_real_prompt_short() {
        // A real prompt at 0 still counts until 300 after "ok" at 100; Byte asks before
        // that, once, as the "ok" is the latest contribution.
        let c = credit(&[prompt(0, 60), prompt(100, 2)], Duration::minutes(5)).unwrap();
        assert_eq!((c.last, c.until), (ts(100), ts(300)));
        let mut cx = Context {
            now: ts(200),
            credit: Some(c),
            ..ctx(0, None)
        };
        assert!(should_ask(&cx));
        cx.last_asked = Some(ts(190));
        assert!(!should_ask(&cx));
    }

    #[test]
    fn questions_cycle() {
        assert_eq!(pick_question(0), pick_question(QUESTIONS.len() as u64));
        assert_ne!(pick_question(0).0, pick_question(1).0);
    }
}
