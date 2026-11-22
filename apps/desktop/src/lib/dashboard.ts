// Everything the dashboard pages show, in one shape. In the app it is built from the
// daemon's history (one rollup per local day); in a plain browser preview it comes from
// `mock.ts`, so the pages can be designed without a daemon.

import { formatDuration, isoDay, localDate, type DayRollup, type History, type ProjectDay } from './api';
import * as mock from './mock';
import type { DayActivity, DayRecap, Marker, Project, Range, Session, Share, Snapshot } from './mock';

export interface Overview {
  days: DayActivity[];
  hand: number;
  ai: number;
  away: number;
  counted: number;
  activeDays: number;
  bestDay: DayActivity | null;
  projects: { name: string; hand: number; ai: number }[];
  languages: Share[];
  tools: Share[];
  steering: {
    /** Prompts after the first, per agent session. */
    reprompts: number | null;
    /** The same for the period before, for comparison. */
    repromptsBefore: number | null;
    /** % of agent-written lines still in the repo a week later. */
    keptAi: number | null;
    checkins: number;
    /** % of the code lines you committed that the agent didn't write. */
    ownCode: number | null;
    /** Prompts that sent the agent back to change files it had already changed. */
    rework: number;
  };
  tokens: { total: string; apiPrice: string; paid: string | null };
}

export interface TodayView {
  date: string;
  now: string | null;
  sessions: Session[];
  markers: Marker[];
  stats: { prompts: number; diffsReviewed: number; checkins: number; commits: number; agentSeconds: number };
  notes: { at: string; text: string }[];
}

/** One project on one day, zero-filled on days it saw no work. */
export interface ProjectDayRow extends ProjectDay {
  date: string;
  /** Check-ins answered for Byte about this project. */
  checkins: number;
  /** What every project's tokens cost that day at API prices, for this one's share. */
  dayCost: number;
}

/** Something that happened in a project, at a local `HH:MM`. */
export type LogEntry =
  | { kind: 'session'; at: string; end: string; seconds: number; counted: boolean; prompts: number }
  | { kind: 'commit'; at: string; commit: string; byAgent: boolean; added: number | null; removed: number | null }
  | { kind: 'checkin' | 'note'; at: string; text: string | null }
  | { kind: 'snapshot'; at: string; branch: string; commit: string; files: number };

export interface LogDay {
  date: string;
  /** Effort that day (Hands-on + Watching). */
  seconds: number;
  /** Oldest first. */
  entries: LogEntry[];
}

export interface ProjectDetail {
  name: string;
  /** Every day since tracking started, oldest first. */
  days: ProjectDayRow[];
  /** Days with anything recorded, newest first. */
  log: LogDay[];
  /** Unix ms of the last thing recorded. */
  lastTs: number | null;
}

export interface Dashboard {
  /** Today, `YYYY-MM-DD`. */
  end: string;
  trackingSince: string;
  /** `server`: effort is the official number; `local`: counted on this computer; `sample`: preview. */
  source: 'server' | 'local' | 'sample';
  today: TodayView;
  byteLine: string;
  /** Every day since tracking started, oldest first. */
  activity: DayActivity[];
  overview(range: Range): Overview;
  /** The last 7 days, per project. */
  projects: Project[];
  /** Everything about one project, or null when nothing was ever recorded for it. */
  project(name: string): ProjectDetail | null;
  /** The last `days` days, newest first. */
  recaps(days: number): DayRecap[];
  /** Newest first. */
  snapshots: Snapshot[];
  planMonthlyUsd: number | null;
}

/** Days in a row with counted time, ending today, and the longest run ever. */
export function streaks(days: DayActivity[]): { current: number; best: number } {
  let best = 0;
  let run = 0;
  for (const d of days) {
    run = d.hand + d.ai > 0 ? run + 1 : 0;
    best = Math.max(best, run);
  }
  return { current: run, best };
}

// ---- formatting helpers ----------------------------------------------------------------

const pad = (n: number) => String(n).padStart(2, '0');

/** Unix ms -> `HH:MM` local, 24-hour (what the timeline positions by). */
function hhmm(ms: number): string {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** `3_400_000` -> `3.4M`. */
export function compactNumber(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)}B`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${Math.round(n / 1e3)}K`;
  return String(n);
}

export function dollars(v: number): string {
  if (v < 10) return `$${v.toFixed(2)}`;
  return `$${Math.round(v).toLocaleString('en-US')}`;
}

/** "12 min ago", "3 h ago", "Yesterday", "Thursday", "2 Nov". */
export function lastActive(ms: number | null, now = Date.now()): string {
  if (!ms) return '–';
  const min = Math.round((now - ms) / 60000);
  if (min < 1) return 'Just now';
  if (min < 60) return `${min} min ago`;
  const today = localDate(isoDay(new Date(now)));
  const days = Math.round((today.getTime() - localDate(isoDay(new Date(ms))).getTime()) / 86_400_000);
  if (days === 0) return `${Math.round(min / 60)} h ago`;
  if (days === 1) return 'Yesterday';
  if (days < 7) return new Date(ms).toLocaleDateString('en-GB', { weekday: 'long' });
  return new Date(ms).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
}

export function addDays(iso: string, n: number): string {
  const d = localDate(iso);
  d.setDate(d.getDate() + n);
  return isoDay(d);
}

export function sumMaps(maps: Record<string, number>[]): Share[] {
  const out = new Map<string, number>();
  for (const m of maps) for (const [k, v] of Object.entries(m)) out.set(k, (out.get(k) ?? 0) + v);
  return [...out].map(([name, seconds]) => ({ name, seconds })).sort((a, b) => b.seconds - a.seconds);
}

export const ratio = (a: number, b: number) => (b > 0 ? a / b : null);
export const pct = (a: number, b: number) => (b > 0 ? Math.round((a / b) * 100) : null);
const projectName = (p: string | null) => p ?? 'No project';

/** Where a project's page lives (the app is prerendered, so the name rides in the query). */
export const projectHref = (name: string) => `/projects/view?name=${encodeURIComponent(name)}`;

export function emptyProjectDay(date: string, project: string | null): ProjectDayRow {
  return {
    date,
    project,
    hand: 0,
    ai: 0,
    away: 0,
    prompts: 0,
    tasks: 0,
    reprompts: 0,
    commits: 0,
    languages: {},
    tools: {},
    last_ts: null,
    ai_lines_checked: 0,
    ai_lines_kept: 0,
    rework_rounds: 0,
    agent_lines: 0,
    own_lines: 0,
    tokens: { input: 0, output: 0, cache_read: 0, cache_write: 0 },
    cost_usd: 0,
    checkins: 0,
    dayCost: 0
  };
}

// ---- from the daemon's history -------------------------------------------------------------

export function fromHistory(h: History): Dashboard {
  const days = h.days;
  const end = h.today;
  const byDate = new Map(days.map((d) => [d.date, d]));
  const todayRoll: DayRollup | undefined = byDate.get(end);
  const activity: DayActivity[] = days.map((d) => ({ date: d.date, hand: d.hand, ai: d.ai, away: d.away }));
  const plan = h.settings.plan_monthly_usd;

  const lastN = (n: number) => days.slice(-n);

  function overview(range: Range): Overview {
    const span = mock.ranges.find((r) => r.id === range)?.days ?? null;
    const slice = span ? lastN(span) : days;
    const act = slice.map((d) => ({ date: d.date, hand: d.hand, ai: d.ai, away: d.away }));
    const hand = slice.reduce((t, d) => t + d.hand, 0);
    const ai = slice.reduce((t, d) => t + d.ai, 0);
    const away = slice.reduce((t, d) => t + d.away, 0);
    const best = act.reduce<DayActivity | null>((b, d) => (d.hand + d.ai > (b ? b.hand + b.ai : 0) ? d : b), null);

    const proj = new Map<string, { name: string; hand: number; ai: number }>();
    for (const d of slice)
      for (const p of d.projects) {
        const name = projectName(p.project);
        const row = proj.get(name) ?? { name, hand: 0, ai: 0 };
        row.hand += p.hand;
        row.ai += p.ai;
        proj.set(name, row);
      }

    const reprompts = (ds: DayRollup[]) =>
      ratio(
        ds.reduce((t, d) => t + d.reprompts, 0),
        ds.reduce((t, d) => t + d.tasks, 0)
      );
    const before = span ? days.slice(Math.max(0, days.length - 2 * span), days.length - span) : [];

    // Kept code is judged a week after it was written: look at lines from a week earlier.
    const keptWindow = span
      ? days.filter((d) => d.date >= addDays(end, -span - 6) && d.date <= addDays(end, -7))
      : days;
    const kept = pct(
      keptWindow.reduce((t, d) => t + d.ai_lines_kept, 0),
      keptWindow.reduce((t, d) => t + d.ai_lines_checked, 0)
    );

    const tokens = slice.reduce((t, d) => t + d.tokens.input + d.tokens.output + d.tokens.cache_read + d.tokens.cache_write, 0);
    const cost = slice.reduce((t, d) => t + d.cost_usd, 0);
    // The subscription, spread evenly over the days in the range.
    const paid = plan === null ? null : dollars((plan * slice.length) / 30.4);

    return {
      days: act,
      hand,
      ai,
      away,
      counted: hand + ai,
      activeDays: act.filter((d) => d.hand + d.ai > 0).length,
      bestDay: best,
      projects: [...proj.values()],
      languages: sumMaps(slice.map((d) => d.languages)).slice(0, 6),
      tools: sumMaps(slice.map((d) => d.tools)).slice(0, 6),
      steering: {
        reprompts: reprompts(slice),
        repromptsBefore: before.length ? reprompts(before) : null,
        keptAi: kept,
        checkins: slice.reduce((t, d) => t + d.checkins, 0),
        ownCode: pct(
          slice.reduce((t, d) => t + (d.own_lines ?? 0), 0),
          slice.reduce((t, d) => t + (d.own_lines ?? 0) + (d.agent_lines ?? 0), 0)
        ),
        rework: slice.reduce((t, d) => t + (d.rework_rounds ?? 0), 0)
      },
      tokens: { total: compactNumber(tokens), apiPrice: dollars(cost), paid }
    };
  }

  // ---- today ----
  const blocks = todayRoll?.blocks ?? [];
  const dayEnd = localDate(end).getTime() + 86_400_000 - 60_000;
  const sessions: Session[] = blocks.map((b) => ({
    start: hhmm(b.start),
    end: hhmm(Math.min(b.end, dayEnd)),
    counted: b.counted,
    task: b.prompts ? `${b.prompts} prompt${b.prompts === 1 ? '' : 's'}` : 'At the computer',
    project: b.project,
    prompts: b.prompts,
    seconds: b.seconds
  }));
  const markerLabel = (m: DayRollup['markers'][number]) =>
    m.kind === 'commit'
      ? `Commit${m.commit ? ` ${m.commit}` : ''}${m.by_agent ? ' (agent)' : ''}`
      : m.kind === 'note'
        ? 'Note'
        : m.kind === 'snapshot'
          ? 'Snapshot'
          : 'Check-in';
  const today: TodayView = {
    date: end,
    now: hhmm(Date.now()),
    sessions,
    markers: (todayRoll?.markers ?? []).map((m) => ({
      at: hhmm(m.ts),
      kind: m.kind === 'commit' ? 'commit' : 'checkin',
      label: markerLabel(m)
    })),
    stats: {
      prompts: todayRoll?.prompts ?? 0,
      diffsReviewed: todayRoll?.diffs_reviewed ?? 0,
      checkins: todayRoll?.checkins ?? 0,
      commits: todayRoll?.commits ?? 0,
      agentSeconds: todayRoll?.agent_seconds ?? 0
    },
    notes: (todayRoll?.markers ?? [])
      .filter((m) => m.text)
      .map((m) => ({ at: hhmm(m.ts), text: m.text as string }))
  };

  // ---- Byte's line: one honest observation about today ----
  const yesterday = byDate.get(addDays(end, -1));
  const streak = streaks(activity).current;
  const effort = (todayRoll?.hand ?? 0) + (todayRoll?.ai ?? 0);
  const rate = (d?: DayRollup) => (d && d.tasks ? d.reprompts / d.tasks : null);
  const rNow = rate(todayRoll);
  const rThen = rate(yesterday);
  let byteLine: string;
  if (effort === 0) byteLine = 'Nothing counted yet today. Your first prompt or keystroke starts the clock.';
  else if (rNow !== null && rThen !== null && rThen > 0 && rNow <= rThen * 0.85)
    byteLine = `You reprompted ${Math.round((1 - rNow / rThen) * 100)}% less than yesterday. Good steering.`;
  else if (yesterday && effort > yesterday.hand + yesterday.ai && yesterday.hand + yesterday.ai > 0)
    byteLine = `${formatDuration(effort - yesterday.hand - yesterday.ai)} more effort than yesterday already.`;
  else if (streak >= 3) byteLine = `${streak} days in a row. Keep it going.`;
  else byteLine = `${formatDuration(effort)} of effort so far today.`;

  // ---- projects, last 7 days ----
  const week = lastN(7);
  const weekDates = Array.from({ length: 7 }, (_, i) => addDays(end, i - 6));
  const names = new Set(week.flatMap((d) => d.projects.filter((p) => p.hand + p.ai > 0).map((p) => projectName(p.project))));
  const projects: Project[] = [...names]
    .map((name) => {
      const rows = week.flatMap((d) => d.projects.filter((p) => projectName(p.project) === name));
      const all = days.flatMap((d) => d.projects.filter((p) => projectName(p.project) === name));
      const hand = rows.reduce((t, p) => t + p.hand, 0);
      const ai = rows.reduce((t, p) => t + p.ai, 0);
      const langs = sumMaps(rows.map((p) => p.languages)).slice(0, 2).map((s) => s.name);
      const tool = sumMaps(rows.map((p) => p.tools))[0]?.name;
      return {
        name,
        stack: [...langs, ...(tool ? [tool] : [])],
        countedSeconds: hand + ai,
        last7: weekDates.map((date) => {
          const p = byDate.get(date)?.projects.find((x) => projectName(x.project) === name);
          return p ? Math.round((p.hand + p.ai) / 60) : 0;
        }),
        handShare: hand + ai ? Math.round((hand / (hand + ai)) * 100) : 0,
        keptAi:
          pct(
            all.reduce((t, p) => t + p.ai_lines_kept, 0),
            all.reduce((t, p) => t + p.ai_lines_checked, 0)
          ) ?? 0,
        reprompts:
          ratio(
            rows.reduce((t, p) => t + p.reprompts, 0),
            rows.reduce((t, p) => t + p.tasks, 0)
          ) ?? 0,
        lastActive: lastActive(Math.max(0, ...all.map((p) => p.last_ts ?? 0)) || null)
      };
    })
    .sort((a, b) => b.countedSeconds - a.countedSeconds);

  // ---- one project ----
  function project(name: string): ProjectDetail | null {
    const mine = <T extends { project: string | null }>(x: T) => projectName(x.project) === name;
    const rows: ProjectDayRow[] = days.map((d) => {
      const p = d.projects.find(mine);
      const checkins = d.markers.filter((m) => m.kind === 'checkin' && mine(m)).length;
      const dayCost = d.cost_usd;
      return p
        ? { ...p, date: d.date, checkins, dayCost }
        : { ...emptyProjectDay(d.date, name), checkins, dayCost };
    });
    const log: LogDay[] = [];
    for (let i = days.length - 1; i >= 0; i--) {
      const d = days[i];
      const dEnd = localDate(d.date).getTime() + 86_400_000 - 60_000;
      const timed: { ts: number; entry: LogEntry }[] = [
        ...d.blocks.filter(mine).map((b) => ({
          ts: b.start,
          entry: {
            kind: 'session',
            at: hhmm(b.start),
            end: hhmm(Math.min(b.end, dEnd)),
            // A block that didn't count has no counted seconds: show how long the agent ran.
            seconds: b.counted ? b.seconds : Math.round((Math.min(b.end, dEnd) - b.start) / 1000),
            counted: b.counted,
            prompts: b.prompts
          } satisfies LogEntry
        })),
        ...d.markers.filter(mine).map((m) => {
          const at = hhmm(m.ts);
          const entry: LogEntry =
            m.kind === 'commit'
              ? {
                  kind: 'commit',
                  at,
                  commit: m.commit ?? '',
                  byAgent: !!m.by_agent,
                  added: m.lines_added ?? null,
                  removed: m.lines_removed ?? null
                }
              : m.kind === 'snapshot'
                ? { kind: 'snapshot', at, branch: m.branch ?? '', commit: m.commit ?? '', files: m.files_changed ?? 0 }
                : { kind: m.kind, at, text: m.text ?? null };
          return { ts: m.ts, entry };
        })
      ];
      if (timed.length === 0) continue;
      const row = rows[i];
      log.push({
        date: d.date,
        seconds: row.hand + row.ai,
        entries: timed.sort((a, b) => a.ts - b.ts).map((t) => t.entry)
      });
    }
    if (log.length === 0 && !rows.some((r) => r.hand + r.ai + r.away > 0)) return null;
    const lastTs = Math.max(0, ...rows.map((r) => r.last_ts ?? 0)) || null;
    return { name, days: rows, log, lastTs };
  }

  // ---- recaps ----
  function factsLine(d: DayRollup): string {
    const top = d.projects.filter((p) => p.hand + p.ai > 0).slice(0, 2);
    const parts = [
      top.map((p) => `${formatDuration(p.hand + p.ai)} on ${projectName(p.project)}`).join(', '),
      d.prompts ? `${d.prompts} prompt${d.prompts === 1 ? '' : 's'}` : '',
      d.commits ? `${d.commits} commit${d.commits === 1 ? '' : 's'}` : ''
    ].filter(Boolean);
    return parts.length ? `${parts.join(', ')}.` : 'A little time counted.';
  }
  function recaps(n: number): DayRecap[] {
    const out: DayRecap[] = [];
    for (let i = 0; i < n; i++) {
      const date = addDays(end, -i);
      const d = byDate.get(date);
      const effortD = d ? d.hand + d.ai : 0;
      out.push({
        date,
        handSeconds: d?.hand ?? 0,
        aiSeconds: d?.ai ?? 0,
        awaySeconds: d?.away ?? 0,
        checkins: d?.checkins ?? 0,
        topProject: d && effortD ? projectName(d.projects.find((p) => p.hand + p.ai > 0)?.project ?? null) : null,
        summary: !d || effortD === 0 ? 'Nothing tracked.' : (d.summary ?? factsLine(d))
      });
    }
    return out;
  }

  // ---- snapshots ----
  const snapshots: Snapshot[] = days
    .flatMap((d) =>
      d.markers
        .filter((m) => m.kind === 'snapshot')
        .map((m) => {
          const block = d.blocks.find((b) => b.counted && b.start <= m.ts + 60_000 && b.end >= m.ts - 60_000);
          return {
            date: d.date,
            at: hhmm(m.ts),
            project: projectName(m.project),
            branch: m.branch ?? '',
            commit: m.commit ?? '',
            filesChanged: m.files_changed ?? 0,
            window: block ? `${hhmm(block.start)}–${hhmm(block.end)}` : '–',
            ts: m.ts
          };
        })
    )
    .sort((a, b) => b.ts - a.ts)
    .map(({ ts: _ts, ...s }) => s);

  return {
    end,
    trackingSince: h.since ?? end,
    source: h.source,
    today,
    byteLine,
    activity,
    overview,
    projects,
    project,
    recaps,
    snapshots,
    planMonthlyUsd: plan
  };
}

// ---- from the sample data (browser preview) ------------------------------------------------

export function fromMock(): Dashboard {
  const end = mock.today.date;
  return {
    end,
    trackingSince: mock.trackingSince,
    source: 'sample',
    today: { ...mock.today, notes: mock.byte.notes },
    byteLine: mock.byte.line,
    activity: mock.activity(end),
    overview: (range) => mock.overview(range, end),
    projects: mock.projects,
    project: (name) => mock.projectDetail(name, end),
    recaps: (n) => mock.recaps(end, n),
    snapshots: mock.snapshots,
    planMonthlyUsd: 20
  };
}
