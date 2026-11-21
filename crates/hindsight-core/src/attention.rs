//! Attention crediting.
//!
//! Hours only count while the human is paying attention. Every *human signal* (prompt,
//! editor activity, diff review, check-in answer, browser research, commit, or keyboard and
//! mouse input while an agent app is the focused window) opens or extends an attention
//! window of `N` seconds (default 90). The window closes early at a `FocusLost` event,
//! when the agent app is no longer the focused window (another app, or minimized).
//!
//! # Model
//! * `W` – union of `[t, min(t + N, next FocusLost after t)]` for every human signal.
//! * `H` – **human time**: the span between two consecutive human signals when the gap is
//!   at most `N` (a gap of exactly `N` still counts) and focus was not lost in between.
//!   There is no trailing credit after the last signal. Each span is attributed to the
//!   project of the later signal.
//! * `A` – **agent runs**: from `AgentRunStarted` to `AgentRunFinished`, extended by
//!   `ToolUsed`. A run that never finishes (Claude Code does not fire `Stop` on interrupt)
//!   is closed at the earliest of: the next prompt in the same session, last agent
//!   activity + [`RUN_IDLE_TIMEOUT_SECS`], or `now`.
//! * **One agent at a time**: nobody reviews two agents at once. Where runs overlap, the
//!   time belongs to the run whose session was prompted most recently (ties go to the run
//!   that started first). The other runs' overlapping time is never credited.
//! * **AI-assisted time** = `(owned A ∩ W) − H`.
//! * **Unattended** = `A − (owned A ∩ W)`: agent time nobody was watching.
//!
//! Output intervals are sorted, never overlap, and are merged when they touch.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::event::{Event, EventKind};

/// Default attention window: how long after your last input a stretch still counts.
pub const DEFAULT_WINDOW_SECS: i64 = 90;

/// An agent run with no `Stop` is considered over this long after its last activity.
/// Independent of the attention window: it describes the agent, not the human.
pub const RUN_IDLE_TIMEOUT_SECS: i64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttentionConfig {
    /// Length of the attention window opened by each human signal.
    pub window: Duration,
}

impl Default for AttentionConfig {
    fn default() -> Self {
        Self::with_seconds(DEFAULT_WINDOW_SECS)
    }
}

impl AttentionConfig {
    /// A fixed window of `seconds` (at least one second).
    pub fn with_seconds(seconds: i64) -> Self {
        Self {
            window: Duration::seconds(seconds.max(1)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditKind {
    /// The human was actively working.
    Human,
    /// An AI agent was working while the human was paying attention.
    AiAssisted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditedInterval {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub project: Option<String>,
    pub kind: CreditKind,
}

impl CreditedInterval {
    pub fn seconds(&self) -> i64 {
        (self.end - self.start).num_seconds()
    }
}

/// Credited time within a single minute, the unit synced to the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinuteBucket {
    /// Unix seconds, aligned to the start of the minute.
    pub minute: i64,
    pub project: Option<String>,
    pub human_s: u32,
    pub ai_s: u32,
    pub checkins: u32,
}

// ---------------------------------------------------------------------------
// Interval-set helpers (milliseconds, half-open, sorted & merged)
// ---------------------------------------------------------------------------

type Span = (i64, i64);

fn merge(mut v: Vec<Span>) -> Vec<Span> {
    v.retain(|(s, e)| e > s);
    v.sort_unstable();
    let mut out: Vec<Span> = Vec::with_capacity(v.len());
    for (s, e) in v {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

fn intersect(a: &[Span], b: &[Span]) -> Vec<Span> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        let s = a[i].0.max(b[j].0);
        let e = a[i].1.min(b[j].1);
        if e > s {
            out.push((s, e));
        }
        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

fn subtract(a: &[Span], b: &[Span]) -> Vec<Span> {
    let mut out = Vec::new();
    for &(s, e) in a {
        let mut cur = s;
        let first = b.partition_point(|&(_, be)| be <= s);
        for &(bs, be) in &b[first..] {
            if bs >= e {
                break;
            }
            if bs > cur {
                out.push((cur, bs));
            }
            cur = cur.max(be);
            if cur >= e {
                break;
            }
        }
        if cur < e {
            out.push((cur, e));
        }
    }
    out
}

fn from_ms(ms: i64) -> DateTime<Utc> {
    Utc.timestamp_millis_opt(ms).single().unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Crediting
// ---------------------------------------------------------------------------

struct Run {
    start: i64,
    last: i64,
    project: Option<String>,
}

type Segs = Vec<(Span, Option<String>)>;

/// A finished (or force-closed) agent run.
struct RunSeg {
    span: Span,
    project: Option<String>,
    session: Option<String>,
}

/// Processing order for events that share a timestamp: close runs before opening new ones.
fn rank(kind: EventKind) -> u8 {
    match kind {
        EventKind::AgentRunFinished => 0,
        EventKind::PromptSubmitted => 1,
        EventKind::AgentRunStarted => 2,
        _ => 3,
    }
}

fn close_run(run: Run, end: i64, session: Option<String>, runs: &mut Vec<RunSeg>) {
    runs.push(RunSeg {
        span: (run.start, end.max(run.start)),
        project: run.project,
        session,
    });
}

/// Human time, AI-assisted time and unattended agent time, computed together so they
/// always agree with each other.
struct Analysis {
    human: Segs,
    ai: Segs,
    unattended: Segs,
}

fn analyze(events: &[Event], cfg: &AttentionConfig, now: DateTime<Utc>) -> Analysis {
    let n = cfg.window.num_milliseconds().max(1);
    let now_ms = now.timestamp_millis();

    let mut sorted: Vec<&Event> = events.iter().collect();
    sorted.sort_by_key(|e| (e.ts.timestamp_millis(), rank(e.kind)));

    // --- focus loss closes attention early --------------------------------------------
    let focus_lost: Vec<i64> = sorted
        .iter()
        .filter(|e| e.kind == EventKind::FocusLost)
        .map(|e| e.ts.timestamp_millis())
        .collect();
    // First focus loss strictly after `t`, or "never".
    let next_focus_loss = |t: i64| {
        let i = focus_lost.partition_point(|&u| u <= t);
        focus_lost.get(i).copied().unwrap_or(i64::MAX)
    };

    // --- human signals -> H and W -------------------------------------------------
    let signals: Vec<(i64, &Option<String>)> = sorted
        .iter()
        .filter(|e| e.kind.is_human_signal())
        .map(|e| (e.ts.timestamp_millis(), &e.project))
        .collect();

    let window: Vec<Span> = merge(
        signals
            .iter()
            .map(|&(t, _)| (t, t.saturating_add(n).min(next_focus_loss(t))))
            .collect(),
    );

    let mut human: Segs = Vec::new();
    for pair in signals.windows(2) {
        let ((a, pa), (b, pb)) = (pair[0], pair[1]);
        let gap = b - a;
        if gap > 0 && gap <= n && next_focus_loss(a) >= b {
            human.push(((a, b), pb.clone().or_else(|| pa.clone())));
        }
    }
    let human_set = merge(human.iter().map(|(s, _)| *s).collect());

    // --- agent runs, and which one you were watching -----------------------------------
    let runs = collect_runs(&sorted, now_ms);
    let mut prompts: HashMap<&Option<String>, Vec<i64>> = HashMap::new();
    for e in sorted
        .iter()
        .filter(|e| e.kind == EventKind::PromptSubmitted)
    {
        prompts
            .entry(&e.meta.session_hash)
            .or_default()
            .push(e.ts.timestamp_millis());
    }
    let owned = owned_pieces(&runs, &prompts);

    // --- AI-assisted = (owned A ∩ W) − H; attended = owned A ∩ W ------------------------
    let mut ai: Segs = Vec::new();
    let mut attended: Vec<Vec<Span>> = vec![Vec::new(); runs.len()];
    for (piece, i) in owned {
        let inside = intersect(&[piece], &window);
        ai.extend(
            subtract(&inside, &human_set)
                .into_iter()
                .map(|sp| (sp, runs[i].project.clone())),
        );
        attended[i].extend(inside);
    }

    // --- unattended = A − attended -----------------------------------------------------
    let unattended: Segs = runs
        .iter()
        .zip(attended)
        .flat_map(|(run, att)| {
            subtract(&[run.span], &merge(att))
                .into_iter()
                .map(|sp| (sp, run.project.clone()))
        })
        .collect();

    Analysis {
        human,
        ai,
        unattended,
    }
}

/// Split the union of all runs into disjoint pieces, each owned by exactly one run: the
/// one whose session was prompted most recently at that moment (ties go to the earlier
/// start). Returns `(piece, run index)` sorted by time.
fn owned_pieces(
    runs: &[RunSeg],
    prompts: &HashMap<&Option<String>, Vec<i64>>,
) -> Vec<(Span, usize)> {
    let mut cuts: Vec<i64> = runs.iter().flat_map(|r| [r.span.0, r.span.1]).collect();
    cuts.extend(prompts.values().flatten().copied());
    cuts.sort_unstable();
    cuts.dedup();

    let last_prompt = |session: &Option<String>, at: i64| -> Option<i64> {
        let times = prompts.get(session)?;
        let i = times.partition_point(|&p| p <= at);
        i.checked_sub(1).map(|i| times[i])
    };

    let mut out: Vec<(Span, usize)> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        // `runs` is sorted by start, so stop at the first run that starts after `a`.
        let owner = runs
            .iter()
            .enumerate()
            .take_while(|(_, r)| r.span.0 <= a)
            .filter(|(_, r)| r.span.1 >= b)
            .max_by_key(|(i, r)| (last_prompt(&r.session, a), Reverse(r.span.0), Reverse(*i)))
            .map(|(i, _)| i);
        if let Some(i) = owner {
            match out.last_mut() {
                Some((sp, j)) if *j == i && sp.1 == a => sp.1 = b,
                _ => out.push(((a, b), i)),
            }
        }
    }
    out
}

/// Turn a list of events (any order) into credited intervals.
///
/// `now` bounds runs that are still open, so credit never extends into the future.
pub fn credit(
    events: &[Event],
    cfg: &AttentionConfig,
    now: DateTime<Utc>,
) -> Vec<CreditedInterval> {
    let Analysis {
        human: human_segs,
        ai: ai_segs,
        ..
    } = analyze(events, cfg, now);

    // --- assemble, sort, merge touching neighbours ------------------------------------
    let mut all: Vec<CreditedInterval> = human_segs
        .into_iter()
        .map(|(sp, p)| (sp, p, CreditKind::Human))
        .chain(
            ai_segs
                .into_iter()
                .map(|(sp, p)| (sp, p, CreditKind::AiAssisted)),
        )
        .filter(|((s, e), _, _)| e > s)
        .map(|((s, e), project, kind)| CreditedInterval {
            start: from_ms(s),
            end: from_ms(e),
            project,
            kind,
        })
        .collect();
    all.sort_by_key(|i| (i.start, i.end));

    let mut out: Vec<CreditedInterval> = Vec::with_capacity(all.len());
    for iv in all {
        let touching = out
            .iter_mut()
            .rev()
            .take(4)
            .find(|l| l.kind == iv.kind && l.project == iv.project && l.end == iv.start);
        match touching {
            Some(last) => last.end = iv.end,
            None => out.push(iv),
        }
    }
    out
}

/// A span during which an agent was running while the human was *not* paying attention.
/// It is never credited.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnattendedRun {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub project: Option<String>,
}

/// Agent time nobody was watching: run time outside every attention window, plus time
/// a run spent overlapping the agent you *were* watching.
///
/// Together with [`credit`] this splits all agent run time into counted and not counted,
/// so people can see how much of the agent's work happened while they were away or
/// looking at another agent. Spans from parallel sessions may overlap; callers that sum
/// them should take the union.
pub fn unattended_runs(
    events: &[Event],
    cfg: &AttentionConfig,
    now: DateTime<Utc>,
) -> Vec<UnattendedRun> {
    analyze(events, cfg, now)
        .unattended
        .into_iter()
        .filter(|((s, e), _)| e > s)
        .map(|((s, e), project)| UnattendedRun {
            start: from_ms(s),
            end: from_ms(e),
            project,
        })
        .collect()
}

/// Build agent runs from time-sorted events, sorted by start.
fn collect_runs(sorted: &[&Event], now_ms: i64) -> Vec<RunSeg> {
    let n = RUN_IDLE_TIMEOUT_SECS * 1000;
    let mut open: HashMap<Option<String>, Run> = HashMap::new();
    let mut runs: Vec<RunSeg> = Vec::new();

    for e in sorted {
        let t = e.ts.timestamp_millis();
        let key = e.meta.session_hash.clone();
        match e.kind {
            EventKind::AgentRunStarted => {
                if let Some(prev) = open.remove(&key) {
                    let end = (prev.last + n).min(t);
                    close_run(prev, end, key.clone(), &mut runs);
                }
                open.insert(
                    key,
                    Run {
                        start: t,
                        last: t,
                        project: e.project.clone(),
                    },
                );
            }
            EventKind::ToolUsed => {
                let run = open.entry(key).or_insert_with(|| Run {
                    start: t,
                    last: t,
                    project: e.project.clone(),
                });
                run.last = run.last.max(t);
                if run.project.is_none() {
                    run.project = e.project.clone();
                }
            }
            EventKind::AgentRunFinished => {
                if let Some(run) = open.remove(&key) {
                    close_run(run, t, key, &mut runs);
                }
            }
            EventKind::PromptSubmitted => {
                // A new prompt while a run is open means Stop never fired.
                if let Some(prev) = open.remove(&key) {
                    let end = (prev.last + n).min(t);
                    close_run(prev, end, key, &mut runs);
                }
            }
            _ => {}
        }
    }
    for (key, run) in open {
        let end = (run.last + n).min(now_ms);
        close_run(run, end, key, &mut runs);
    }
    runs.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.session.cmp(&b.session)));
    runs
}

/// Split credited intervals into per-minute buckets (plus check-in counts from `events`).
pub fn minute_buckets(intervals: &[CreditedInterval], events: &[Event]) -> Vec<MinuteBucket> {
    const MIN_MS: i64 = 60_000;
    // (minute_start_ms, project) -> (human_ms, ai_ms, checkins)
    let mut acc: BTreeMap<(i64, Option<String>), (i64, i64, u32)> = BTreeMap::new();

    for iv in intervals {
        let (mut s, e) = (iv.start.timestamp_millis(), iv.end.timestamp_millis());
        while s < e {
            let minute = s.div_euclid(MIN_MS) * MIN_MS;
            let chunk_end = e.min(minute + MIN_MS);
            let entry = acc.entry((minute, iv.project.clone())).or_default();
            match iv.kind {
                CreditKind::Human => entry.0 += chunk_end - s,
                CreditKind::AiAssisted => entry.1 += chunk_end - s,
            }
            s = chunk_end;
        }
    }
    for ev in events
        .iter()
        .filter(|e| e.kind == EventKind::CheckinAnswered)
    {
        let minute = ev.ts.timestamp_millis().div_euclid(MIN_MS) * MIN_MS;
        acc.entry((minute, ev.project.clone())).or_default().2 += 1;
    }

    acc.into_iter()
        .map(|((minute, project), (h, a, checkins))| {
            let human_s = ((h + 500) / 1000).min(60);
            let ai_s = ((a + 500) / 1000).min(60 - human_s);
            MinuteBucket {
                minute: minute / 1000,
                project,
                human_s: human_s as u32,
                ai_s: ai_s as u32,
                checkins,
            }
        })
        // Sub-second blips round to nothing; don't sync empty buckets.
        .filter(|b| b.human_s > 0 || b.ai_s > 0 || b.checkins > 0)
        .collect()
}

/// Convenience: events -> credited intervals -> minute buckets.
pub fn build_buckets(
    events: &[Event],
    cfg: &AttentionConfig,
    now: DateTime<Utc>,
) -> Vec<MinuteBucket> {
    minute_buckets(&credit(events, cfg, now), events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Source;
    use CreditKind::{AiAssisted as Ai, Human as H};
    use EventKind::*;

    const FAR: i64 = 1_000_000;

    /// Most tests use a round 300s window so the arithmetic stays readable.
    fn cfg() -> AttentionConfig {
        AttentionConfig::with_seconds(300)
    }

    fn unattended(events: &[Event]) -> Vec<(i64, i64)> {
        unattended_runs(events, &cfg(), ts(FAR))
            .into_iter()
            .map(|r| (r.start.timestamp(), r.end.timestamp()))
            .collect()
    }

    #[test]
    fn unattended_is_the_run_outside_the_window() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(AgentRunFinished, 1000),
        ];
        assert_eq!(unattended(&events), [(300, 1000)]);
    }

    #[test]
    fn unattended_is_empty_while_you_keep_reopening_the_window() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(DiffReviewed, 250),
            ev(DiffReviewed, 500),
            ev(AgentRunFinished, 700),
        ];
        // Windows chain 0-300, 250-550, 500-800, which covers the whole run.
        assert!(unattended(&events).is_empty());
    }

    #[test]
    fn unattended_plus_credited_covers_the_whole_run() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(EditorActivity, 120),
            ev(AgentRunFinished, 1000),
        ];
        let cfg = cfg();
        let credited: i64 = credit(&events, &cfg, ts(FAR))
            .iter()
            .filter(|i| i.kind == Ai)
            .map(CreditedInterval::seconds)
            .sum();
        let away: i64 = unattended(&events).iter().map(|(s, e)| e - s).sum();
        // Human time overlaps the run (0..120), so the run (1000s) splits as
        // human 120 + assisted + away.
        let human: i64 = credit(&events, &cfg, ts(FAR))
            .iter()
            .filter(|i| i.kind == H)
            .map(CreditedInterval::seconds)
            .sum();
        assert_eq!(human + credited + away, 1000);
    }

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).unwrap()
    }
    fn ev(kind: EventKind, secs: i64) -> Event {
        Event::new(ts(secs), Source::ClaudeCode, kind)
    }
    fn evp(kind: EventKind, secs: i64, project: &str) -> Event {
        ev(kind, secs).with_project(Some(project.to_string()))
    }
    fn evs(kind: EventKind, secs: i64, session: &str) -> Event {
        ev(kind, secs).with_session(session)
    }
    trait WithSession {
        fn with_session(self, session: &str) -> Self;
    }
    impl WithSession for Event {
        fn with_session(mut self, session: &str) -> Self {
            self.meta.session_hash = Some(session.to_string());
            self
        }
    }
    fn run(events: &[Event]) -> Vec<(CreditKind, i64, i64)> {
        run_with(events, &cfg(), FAR)
    }
    fn run_with(
        events: &[Event],
        cfg: &AttentionConfig,
        now_secs: i64,
    ) -> Vec<(CreditKind, i64, i64)> {
        let out = credit(events, cfg, ts(now_secs));
        // invariant: sorted and never overlapping
        let mut by_time = out.clone();
        by_time.sort_by_key(|i| i.start);
        for w in by_time.windows(2) {
            assert!(w[0].end <= w[1].start, "overlap: {out:?}");
        }
        out.iter()
            .map(|i| (i.kind, i.start.timestamp(), i.end.timestamp()))
            .collect()
    }
    fn total(out: &[(CreditKind, i64, i64)], kind: CreditKind) -> i64 {
        out.iter()
            .filter(|(k, _, _)| *k == kind)
            .map(|(_, s, e)| e - s)
            .sum()
    }

    #[test]
    fn empty_input() {
        assert!(run(&[]).is_empty());
    }

    #[test]
    fn lone_signal_earns_nothing() {
        assert!(run(&[ev(PromptSubmitted, 0)]).is_empty());
    }

    #[test]
    fn continuous_activity_merges_into_one_interval() {
        let events = [
            ev(EditorActivity, 0),
            ev(EditorActivity, 60),
            ev(EditorActivity, 120),
        ];
        assert_eq!(run(&events), vec![(H, 0, 120)]);
    }

    #[test]
    fn idle_gap_longer_than_window_splits_time() {
        let events = [
            ev(EditorActivity, 0),
            ev(EditorActivity, 60),
            ev(EditorActivity, 361),
        ];
        // 60 -> 361 is a 301s gap: not credited. The last signal stands alone.
        assert_eq!(run(&events), vec![(H, 0, 60)]);
    }

    #[test]
    fn gap_of_exactly_the_window_counts() {
        let events = [ev(EditorActivity, 0), ev(EditorActivity, 300)];
        assert_eq!(run(&events), vec![(H, 0, 300)]);
    }

    #[test]
    fn two_sessions_separated_by_idle_gap() {
        let events = [
            ev(EditorActivity, 0),
            ev(EditorActivity, 120),
            ev(EditorActivity, 3_000),
            ev(EditorActivity, 3_090),
        ];
        assert_eq!(run(&events), vec![(H, 0, 120), (H, 3_000, 3_090)]);
    }

    #[test]
    fn overlapping_windows_merge_and_ai_fills_the_remainder() {
        // Signals at 0 and 100 -> W = [0, 400], H = [0, 100]. Agent runs 0..1000.
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(EditorActivity, 100),
            ev(AgentRunFinished, 1_000),
        ];
        let out = run(&events);
        assert_eq!(out, vec![(H, 0, 100), (Ai, 100, 400)]);
        assert_eq!(total(&out, H) + total(&out, Ai), 400);
    }

    #[test]
    fn agent_running_after_window_closes_earns_nothing_more() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(AgentRunFinished, 1_200),
        ];
        assert_eq!(run(&events), vec![(Ai, 0, 300)]);
    }

    #[test]
    fn checkin_answer_reopens_the_window_mid_run() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(CheckinAnswered, 250),
            ev(AgentRunFinished, 1_200),
        ];
        // H = [0,250], W = [0,550] -> AI = [250,550]
        assert_eq!(run(&events), vec![(H, 0, 250), (Ai, 250, 550)]);
    }

    #[test]
    fn late_checkin_after_a_dead_zone_opens_a_second_window() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(CheckinAnswered, 250),
            ev(CheckinAnswered, 800),
            ev(AgentRunFinished, 1_200),
        ];
        // 250 -> 800 gap is 550s: no human time between. W = [0,550] U [800,1100].
        assert_eq!(
            run(&events),
            vec![(H, 0, 250), (Ai, 250, 550), (Ai, 800, 1_100)]
        );
    }

    #[test]
    fn agent_activity_with_no_human_signal_earns_nothing() {
        let events = [
            ev(AgentRunStarted, 0),
            ev(ToolUsed, 10),
            ev(ToolUsed, 20),
            ev(AgentRunFinished, 500),
        ];
        assert!(run(&events).is_empty());
    }

    #[test]
    fn unfinished_run_ends_at_last_activity_plus_window() {
        // No Stop event. Last tool at 200 -> run closes at 500. The editor signal at 250
        // extends W to 550, so the run is the limiting factor. H = [0,250].
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(ToolUsed, 100),
            ev(ToolUsed, 200),
            ev(EditorActivity, 250),
        ];
        assert_eq!(run(&events), vec![(H, 0, 250), (Ai, 250, 500)]);
    }

    #[test]
    fn unfinished_run_is_bounded_by_now() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(ToolUsed, 100),
        ];
        let out = run_with(&events, &cfg(), 150);
        assert_eq!(out, vec![(Ai, 0, 150)]);
    }

    #[test]
    fn next_prompt_closes_a_dangling_run() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(ToolUsed, 100),
            // user interrupted: no Stop. New prompt at 200.
            ev(PromptSubmitted, 200),
            ev(AgentRunStarted, 200),
            ev(AgentRunFinished, 260),
        ];
        // H = [0,200]. Run 1 = [0,200] fully human-covered. Run 2 = [200,260] is AI.
        assert_eq!(run(&events), vec![(H, 0, 200), (Ai, 200, 260)]);
    }

    #[test]
    fn input_order_does_not_matter() {
        let events = vec![
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(EditorActivity, 100),
            ev(AgentRunFinished, 1_000),
        ];
        let mut shuffled = events.clone();
        shuffled.reverse();
        shuffled.swap(0, 2);
        assert_eq!(run(&events), run(&shuffled));
    }

    #[test]
    fn duplicate_timestamps_do_not_create_empty_intervals() {
        let events = [
            ev(EditorActivity, 10),
            ev(EditorActivity, 10),
            ev(EditorActivity, 70),
            ev(EditorActivity, 70),
        ];
        assert_eq!(run(&events), vec![(H, 10, 70)]);
    }

    #[test]
    fn same_timestamp_start_then_prompt_still_opens_a_run() {
        // PromptSubmitted and AgentRunStarted share a timestamp (how the daemon emits them).
        let events = [
            ev(AgentRunStarted, 5),
            ev(PromptSubmitted, 5),
            ev(AgentRunFinished, 65),
        ];
        assert_eq!(run(&events), vec![(Ai, 5, 65)]);
    }

    #[test]
    fn human_time_is_attributed_to_the_later_signal_project() {
        let events = [
            evp(EditorActivity, 0, "a"),
            evp(EditorActivity, 60, "a"),
            evp(EditorActivity, 120, "b"),
        ];
        let out = credit(&events, &cfg(), ts(FAR));
        let got: Vec<_> = out
            .iter()
            .map(|i| (i.project.clone(), i.start.timestamp(), i.end.timestamp()))
            .collect();
        assert_eq!(
            got,
            vec![(Some("a".into()), 0, 60), (Some("b".into()), 60, 120)]
        );
    }

    #[test]
    fn ai_time_uses_the_run_project() {
        let events = [
            evp(PromptSubmitted, 0, "proj"),
            evp(AgentRunStarted, 0, "proj"),
            evp(AgentRunFinished, 100, "proj"),
        ];
        let out = credit(&events, &cfg(), ts(FAR));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].project.as_deref(), Some("proj"));
        assert_eq!(out[0].kind, Ai);
    }

    #[test]
    fn concurrent_sessions_never_double_count() {
        let events = [
            evs(PromptSubmitted, 0, "s1"),
            evs(AgentRunStarted, 0, "s1"),
            evs(AgentRunStarted, 0, "s2"),
            evs(AgentRunFinished, 600, "s1"),
            evs(AgentRunFinished, 600, "s2"),
        ];
        assert_eq!(run(&events), vec![(Ai, 0, 300)]);
    }

    #[test]
    fn human_time_is_never_also_counted_as_ai() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(EditorActivity, 60),
            ev(EditorActivity, 120),
            ev(AgentRunFinished, 200),
        ];
        assert_eq!(run(&events), vec![(H, 0, 120), (Ai, 120, 200)]);
    }

    #[test]
    fn custom_window_length_is_respected() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(AgentRunFinished, 2_000),
        ];
        let out = run_with(&events, &AttentionConfig::with_seconds(600), FAR);
        assert_eq!(out, vec![(Ai, 0, 600)]);
    }

    #[test]
    fn default_window_is_ninety_seconds() {
        assert_eq!(AttentionConfig::default().window, Duration::seconds(90));
        assert_eq!(
            AttentionConfig::with_seconds(0).window,
            Duration::seconds(1)
        );
    }

    #[test]
    fn with_the_default_window_a_quiet_minute_and_a_half_ends_credit() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(UserActive, 60),
            ev(UserActive, 200), // 140s of silence: not counted as human time
            ev(AgentRunFinished, 1_000),
        ];
        let out = run_with(&events, &AttentionConfig::default(), FAR);
        // H = [0,60]; W = [0,150] U [200,290].
        assert_eq!(out, vec![(H, 0, 60), (Ai, 60, 150), (Ai, 200, 290)]);
    }

    // --- focus -----------------------------------------------------------------------

    #[test]
    fn losing_focus_closes_the_window_immediately() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(UserActive, 30),
            ev(FocusLost, 40),
            ev(AgentRunFinished, 1_000),
        ];
        // W = [0,40] instead of [0,330].
        assert_eq!(run(&events), vec![(H, 0, 30), (Ai, 30, 40)]);
        assert_eq!(unattended(&events), [(40, 1_000)]);
    }

    #[test]
    fn human_time_does_not_bridge_a_focus_loss() {
        // Away in another app between 50 and 100: the gap is short, but you weren't here.
        let events = [
            ev(UserActive, 0),
            ev(UserActive, 30),
            ev(FocusLost, 50),
            ev(UserActive, 100),
            ev(UserActive, 130),
        ];
        assert_eq!(run(&events), vec![(H, 0, 30), (H, 100, 130)]);
    }

    #[test]
    fn coming_back_reopens_the_window() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(FocusLost, 10),
            ev(UserActive, 500),
            ev(AgentRunFinished, 600),
        ];
        assert_eq!(run(&events), vec![(Ai, 0, 10), (Ai, 500, 600)]);
    }

    #[test]
    fn focus_loss_is_not_a_human_signal() {
        assert!(!FocusLost.is_human_signal());
        assert!(run(&[ev(FocusLost, 0), ev(FocusLost, 10)]).is_empty());
    }

    // --- one agent at a time -----------------------------------------------------------

    #[test]
    fn the_overlap_goes_to_the_most_recently_prompted_session() {
        let events = [
            evp(PromptSubmitted, 0, "a").with_session("s1"),
            evp(AgentRunStarted, 0, "a").with_session("s1"),
            evp(PromptSubmitted, 100, "b").with_session("s2"),
            evp(AgentRunStarted, 100, "b").with_session("s2"),
            evp(AgentRunFinished, 250, "a").with_session("s1"),
            evp(AgentRunFinished, 250, "b").with_session("s2"),
        ];
        let out = credit(&events, &cfg(), ts(FAR));
        let got: Vec<_> = out
            .iter()
            .map(|i| {
                (
                    i.kind,
                    i.project.as_deref(),
                    i.start.timestamp(),
                    i.end.timestamp(),
                )
            })
            .collect();
        // Human 0..100 (the two prompts), then s2 was prompted last, so 100..250 is s2's.
        assert_eq!(got, vec![(H, Some("b"), 0, 100), (Ai, Some("b"), 100, 250)]);

        // s1 kept running from 100 to 250 while you watched s2: nobody saw that.
        let away: Vec<_> = unattended_runs(&events, &cfg(), ts(FAR))
            .into_iter()
            .map(|r| (r.project, r.start.timestamp(), r.end.timestamp()))
            .collect();
        assert_eq!(away, vec![(Some("a".into()), 100, 250)]);
    }

    #[test]
    fn when_the_watched_agent_finishes_the_other_one_takes_over() {
        let events = [
            evs(PromptSubmitted, 0, "s1"),
            evs(AgentRunStarted, 0, "s1"),
            evs(PromptSubmitted, 10, "s2"),
            evs(AgentRunStarted, 10, "s2"),
            evs(AgentRunFinished, 100, "s2"),
            evs(UserActive, 150, "s1"),
            evs(AgentRunFinished, 200, "s1"),
        ];
        // H = [0,10] U [10,150]; s2 owns 10..100, then only s1 is left (100..200).
        let out = run(&events);
        assert_eq!(out, vec![(H, 0, 150), (Ai, 150, 200)]);
        // s1's 10..100 overlapped s2, which you were watching.
        assert_eq!(unattended(&events), [(10, 100)]);
    }

    #[test]
    fn two_agents_never_add_up_to_more_than_the_clock() {
        let mut events = vec![
            evs(PromptSubmitted, 0, "s1"),
            evs(AgentRunStarted, 0, "s1"),
            evs(PromptSubmitted, 5, "s2"),
            evs(AgentRunStarted, 5, "s2"),
            evs(AgentRunFinished, 600, "s1"),
            evs(AgentRunFinished, 600, "s2"),
        ];
        events.extend((30..=600).step_by(30).map(|t| ev(UserActive, t)));
        let counted: i64 = run(&events).iter().map(|(_, s, e)| e - s).sum();
        assert_eq!(counted, 600);
    }

    #[test]
    fn buckets_split_at_minute_boundaries() {
        let intervals = vec![CreditedInterval {
            start: ts(30),
            end: ts(150),
            project: Some("p".into()),
            kind: H,
        }];
        let b = minute_buckets(&intervals, &[]);
        let got: Vec<_> = b.iter().map(|b| (b.minute, b.human_s, b.ai_s)).collect();
        assert_eq!(got, vec![(0, 30, 0), (60, 60, 0), (120, 30, 0)]);
    }

    #[test]
    fn buckets_never_exceed_sixty_seconds_per_project() {
        let intervals = vec![
            CreditedInterval {
                start: ts(0),
                end: ts(30),
                project: None,
                kind: H,
            },
            CreditedInterval {
                start: ts(30),
                end: ts(60),
                project: None,
                kind: Ai,
            },
        ];
        let b = minute_buckets(&intervals, &[]);
        assert_eq!(b.len(), 1);
        assert!(b[0].human_s + b[0].ai_s <= 60);
        assert_eq!((b[0].human_s, b[0].ai_s), (30, 30));
    }

    #[test]
    fn empty_buckets_are_dropped() {
        // 300 ms of credit rounds to 0 seconds: nothing to sync.
        let iv = CreditedInterval {
            start: ts(0),
            end: ts(0) + Duration::milliseconds(300),
            project: None,
            kind: Ai,
        };
        assert!(minute_buckets(&[iv], &[]).is_empty());
    }

    #[test]
    fn buckets_count_checkins() {
        let events = [
            ev(CheckinAnswered, 10),
            ev(CheckinAnswered, 20),
            ev(CheckinAnswered, 70),
        ];
        let b = build_buckets(&events, &cfg(), ts(FAR));
        let got: Vec<_> = b.iter().map(|b| (b.minute, b.checkins)).collect();
        assert_eq!(got, vec![(0, 2), (60, 1)]);
    }

    #[test]
    fn end_to_end_buckets() {
        let events = [
            ev(PromptSubmitted, 0),
            ev(AgentRunStarted, 0),
            ev(AgentRunFinished, 90),
        ];
        let b = build_buckets(&events, &cfg(), ts(FAR));
        let ai: u32 = b.iter().map(|b| b.ai_s).sum();
        assert_eq!(ai, 90);
    }

    #[test]
    fn helper_set_operations() {
        assert_eq!(
            merge(vec![(5, 10), (0, 3), (3, 4), (9, 12)]),
            vec![(0, 4), (5, 12)]
        );
        assert_eq!(
            intersect(&[(0, 10), (20, 30)], &[(5, 25)]),
            vec![(5, 10), (20, 25)]
        );
        assert_eq!(
            subtract(&[(0, 10)], &[(2, 4), (6, 7)]),
            vec![(0, 2), (4, 6), (7, 10)]
        );
        assert_eq!(subtract(&[(0, 10)], &[(0, 10)]), Vec::<Span>::new());
    }
}
