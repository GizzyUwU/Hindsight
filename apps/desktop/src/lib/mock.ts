// Demo data for everything the daemon can't serve yet. Numbers and names are made up.
// In the app, any card fed from here shows a "Sample" tag (see `live.ts`).

const H = 3600;
const M = 60;

// ---- today ----------------------------------------------------------------------------------

export interface Session {
  /** `HH:MM`, local time. */
  start: string;
  end: string;
  /** Counted = you were paying attention. Not counted = the agent ran with nobody there. */
  counted: boolean;
  task: string;
  project: string | null;
  prompts: number;
  /** Seconds that count inside the block, when it spans short gaps. Defaults to its length. */
  seconds?: number;
}

export interface Marker {
  at: string;
  kind: 'checkin' | 'commit';
  label: string;
}

export const today = {
  date: '2026-11-21',
  countedSeconds: 5 * H + 25 * M,
  awaySeconds: 1 * H + 5 * M,
  handSeconds: 2 * H + 13 * M,
  aiSeconds: 3 * H + 12 * M,
  checkins: 3,
  /** The "now" line on the timeline. */
  now: '17:40',
  sessions: [
    { start: '09:10', end: '10:05', counted: true, task: 'Daemon CLI', project: 'hindsight', prompts: 3 },
    { start: '10:05', end: '10:30', counted: false, task: 'Daemon CLI', project: 'hindsight', prompts: 0 },
    { start: '10:40', end: '12:30', counted: true, task: 'Sync loop refactor', project: 'hindsight', prompts: 5 },
    { start: '14:00', end: '15:20', counted: true, task: 'Move storage to sqlx', project: 'hindsight', prompts: 3 },
    { start: '15:20', end: '16:00', counted: false, task: 'Move storage to sqlx', project: 'hindsight', prompts: 0 },
    { start: '16:10', end: '17:30', counted: true, task: 'Tray menu', project: 'byte-sprites', prompts: 3 }
  ] satisfies Session[],
  markers: [
    { at: '10:52', kind: 'checkin', label: 'Check-in' },
    { at: '12:25', kind: 'commit', label: 'Commit: sync loop batches' },
    { at: '14:18', kind: 'checkin', label: 'Check-in' },
    { at: '16:30', kind: 'checkin', label: 'Check-in' },
    { at: '17:25', kind: 'commit', label: 'Commit: tray menu' }
  ] satisfies Marker[],
  stats: { prompts: 14, diffsReviewed: 9, checkins: 3, commits: 2, agentSeconds: 5 * H + 10 * M }
};

export const week = {
  period: '16–21 November',
  countedSeconds: 21 * H + 50 * M,
  vsLastWeekSeconds: 2 * H + 10 * M,
  streakDays: 9,
  bestStreakDays: 14
};

export const byte = {
  line: 'You reprompted 30% less than yesterday. Good steering.',
  notes: [
    { at: '10:52', text: 'Agent is refactoring the sync loop. Told it to keep the batch size.' },
    { at: '14:18', text: 'It picked the wrong SQLite crate. Switched it to sqlx.' },
    { at: '16:30', text: 'Tray menu works. Popup still flickers on Windows.' }
  ]
};

// ---- projects -------------------------------------------------------------------------------

export interface Project {
  name: string;
  stack: string[];
  countedSeconds: number;
  /** Counted minutes per day, oldest first, ending today. */
  last7: number[];
  /** Share of effort that was Hands-on (prompting, reviewing, typing), 0..100. The rest is Watching. */
  handShare: number;
  /** AI-written lines still in the repo a week later, 0..100. */
  keptAi: number;
  reprompts: number;
  lastActive: string;
}

export const projects: Project[] = [
  {
    name: 'hindsight',
    stack: ['rust', 'tauri', 'Claude Code'],
    countedSeconds: 13 * H + 20 * M,
    last7: [95, 140, 0, 165, 125, 60, 215],
    handShare: 35,
    keptAi: 81,
    reprompts: 1.9,
    lastActive: '12 min ago'
  },
  {
    name: 'byte-sprites',
    stack: ['svelte', 'VS Code'],
    countedSeconds: 3 * H + 10 * M,
    last7: [0, 60, 0, 0, 70, 60, 0],
    handShare: 88,
    keptAi: 74,
    reprompts: 1.2,
    lastActive: 'Yesterday'
  },
  {
    name: 'portfolio-site',
    stack: ['astro', 'Claude Code'],
    countedSeconds: 3 * H,
    last7: [100, 0, 0, 80, 0, 0, 0],
    handShare: 20,
    keptAi: 62,
    reprompts: 3.4,
    lastActive: 'Thursday'
  },
  {
    name: 'arcade-bot',
    stack: ['python', 'Claude Code'],
    countedSeconds: 1 * H + 30 * M,
    last7: [0, 0, 50, 40, 0, 0, 0],
    handShare: 52,
    keptAi: 70,
    reprompts: 2.2,
    lastActive: 'Wednesday'
  },
  {
    name: 'dotfiles',
    stack: ['lua', 'VS Code'],
    countedSeconds: 50 * M,
    last7: [0, 0, 0, 0, 0, 50, 0],
    handShare: 100,
    keptAi: 0,
    reprompts: 0,
    lastActive: 'Yesterday'
  }
];

// ---- recaps ---------------------------------------------------------------------------------

export interface DayRecap {
  date: string;
  handSeconds: number;
  aiSeconds: number;
  awaySeconds: number;
  checkins: number;
  topProject: string | null;
  summary: string;
}

const summaries = [
  'Moved storage to sqlx and fixed the sync loop. Byte caught one wrong crate choice.',
  'Mostly hand coding on sprites. Short agent runs for the export script.',
  'Long review session on the tray menu. Two commits, both kept.',
  'Quiet day. A little portfolio copy and a dependency bump.',
  'Agent-heavy day on the daemon CLI. You steered it back twice.',
  'Paired with the agent on tests. Coverage up, reprompts down.',
  'Planning and research. Most time was reading docs on allowlisted sites.'
];
const topProjects = ['hindsight', 'byte-sprites', 'hindsight', 'portfolio-site', 'hindsight', 'arcade-bot', null];
// minutes of hands-on / watching / unattended per day, repeating
const pattern: [number, number, number][] = [
  [133, 192, 65], [150, 40, 10], [60, 170, 45], [35, 20, 0],
  [70, 210, 80], [90, 140, 30], [0, 0, 0], [120, 95, 20],
  [45, 160, 55], [100, 60, 5], [0, 0, 0], [80, 130, 40],
  [140, 90, 15], [55, 75, 25]
];

const iso = (date: Date) =>
  `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;

/** `days` recaps ending on `endIso`, newest first. */
export function recaps(endIso: string, days: number): DayRecap[] {
  const [y, m, d] = endIso.split('-').map(Number);
  const out: DayRecap[] = [];
  for (let i = 0; i < days; i++) {
    const date = new Date(y, m - 1, d - i);
    const [hand, ai, away] = pattern[i % pattern.length];
    out.push({
      date: iso(date),
      handSeconds: hand * M,
      aiSeconds: ai * M,
      awaySeconds: away * M,
      checkins: hand + ai === 0 ? 0 : 1 + ((i * 3) % 5),
      topProject: hand + ai === 0 ? null : topProjects[i % topProjects.length],
      summary: hand + ai === 0 ? 'Nothing tracked.' : summaries[i % summaries.length]
    });
  }
  return out;
}

// ---- home: everything since tracking started --------------------------------------------------

export const trackingSince = '2026-06-01';

export interface DayActivity {
  date: string;
  /** Seconds of Hands-on, Watching and Unattended time (never counted). */
  hand: number;
  ai: number;
  away: number;
}

/** Deterministic 0..1 noise, so the sample calendar looks the same on every load. */
function noise(n: number): number {
  const x = Math.sin(n * 12.9898 + 78.233) * 43758.5453;
  return x - Math.floor(x);
}

/** Every day from `trackingSince` to `endIso`, oldest first. The last 14 days match `recaps()`. */
export function activity(endIso: string): DayActivity[] {
  const [y, m, d] = endIso.split('-').map(Number);
  const [sy, sm, sd] = trackingSince.split('-').map(Number);
  const days = Math.round((new Date(y, m - 1, d).getTime() - new Date(sy, sm - 1, sd).getTime()) / 86_400_000) + 1;
  const out: DayActivity[] = [];
  for (let i = days - 1; i >= 0; i--) {
    const date = new Date(y, m - 1, d - i);
    let hand = 0;
    let ai = 0;
    let away = 0;
    if (i < pattern.length) {
      [hand, ai, away] = pattern[i];
    } else {
      const weekend = date.getDay() === 0 || date.getDay() === 6;
      if (noise(i) >= (weekend ? 0.4 : 0.14)) {
        const ramp = 0.45 + 0.55 * (1 - i / days); // busier lately
        const total = Math.round((30 + noise(i + 500) * 240) * ramp);
        hand = Math.round(total * (0.25 + noise(i + 900) * 0.5));
        ai = total - hand;
        away = Math.round(ai * noise(i + 1300) * 0.4);
      }
    }
    out.push({ date: iso(date), hand: hand * M, ai: ai * M, away: away * M });
  }
  return out;
}

export type Range = '7d' | '30d' | 'all';

export const ranges: { id: Range; label: string; days: number | null }[] = [
  { id: '7d', label: '7 days', days: 7 },
  { id: '30d', label: '30 days', days: 30 },
  { id: 'all', label: 'All time', days: null }
];

/** [name, share of effort in %, share of that which was Hands-on in %]. */
type Mix = [string, number, number][];

const projectMix: Record<Exclude<Range, '7d'>, Mix> = {
  '30d': [
    ['hindsight', 52, 38],
    ['byte-sprites', 16, 84],
    ['portfolio-site', 13, 24],
    ['arcade-bot', 10, 55],
    ['dotfiles', 5, 100],
    ['advent-2026', 4, 70]
  ],
  all: [
    ['hindsight', 38, 40],
    ['portfolio-site', 17, 30],
    ['arcade-bot', 14, 58],
    ['byte-sprites', 12, 82],
    ['game-jam', 9, 47],
    ['dotfiles', 4, 100],
    ['advent-2026', 3, 70],
    ['notes-cli', 3, 61]
  ]
};

const languageMix: Record<Range, [string, number][]> = {
  '7d': [['Rust', 52], ['TypeScript', 18], ['Svelte', 14], ['Python', 7], ['Astro', 6], ['Lua', 3]],
  '30d': [['Rust', 46], ['TypeScript', 21], ['Svelte', 15], ['Python', 9], ['Astro', 6], ['Lua', 3]],
  all: [['Rust', 37], ['TypeScript', 24], ['Python', 15], ['Svelte', 12], ['Astro', 8], ['Lua', 4]]
};

const toolMix: Record<Range, [string, number][]> = {
  '7d': [['Claude Code', 61], ['VS Code', 29], ['Terminal', 7], ['Neovim', 3]],
  '30d': [['Claude Code', 57], ['VS Code', 32], ['Terminal', 7], ['Neovim', 4]],
  all: [['Claude Code', 49], ['VS Code', 38], ['Terminal', 8], ['Neovim', 5]]
};

const steering: Record<
  Range,
  { reprompts: number; repromptsBefore: number; keptAi: number; checkins: number; ownCode: number; rework: number }
> = {
  '7d': { reprompts: 2.1, repromptsBefore: 2.9, keptAi: 78, checkins: 21, ownCode: 34, rework: 17 },
  '30d': { reprompts: 2.5, repromptsBefore: 3.3, keptAi: 74, checkins: 84, ownCode: 29, rework: 61 },
  all: { reprompts: 2.8, repromptsBefore: 4.6, keptAi: 71, checkins: 402, ownCode: 31, rework: 288 }
};

const tokenUse: Record<Range, { total: string; apiPrice: string; paid: string }> = {
  '7d': { total: '3.4M', apiPrice: '$61', paid: '$9' },
  '30d': { total: '13.8M', apiPrice: '$246', paid: '$20' },
  all: { total: '71M', apiPrice: '$1,270', paid: '$118' }
};

export interface Share {
  name: string;
  seconds: number;
}

/** Everything the Home page shows for one range, built from `activity()` so the numbers add up. */
export function overview(range: Range, endIso: string) {
  const all = activity(endIso);
  const span = ranges.find((r) => r.id === range)?.days ?? null;
  const days = span ? all.slice(-span) : all;

  const hand = days.reduce((t, d) => t + d.hand, 0);
  const ai = days.reduce((t, d) => t + d.ai, 0);
  const away = days.reduce((t, d) => t + d.away, 0);
  const counted = hand + ai;
  const active = days.filter((d) => d.hand + d.ai > 0);
  const best = days.reduce((b, d) => (d.hand + d.ai > b.hand + b.ai ? d : b), days[0]);

  const projectRows =
    range === '7d'
      ? projects.map((p) => {
          const h = Math.round((p.countedSeconds * p.handShare) / 100);
          return { name: p.name, hand: h, ai: p.countedSeconds - h };
        })
      : projectMix[range].map(([name, share, effort]) => {
          const total = (counted * share) / 100;
          return { name, hand: Math.round((total * effort) / 100), ai: Math.round((total * (100 - effort)) / 100) };
        });

  const shares = (mix: [string, number][]): Share[] =>
    mix.map(([name, pct]) => ({ name, seconds: Math.round((counted * pct) / 100) }));

  return {
    days,
    hand,
    ai,
    away,
    counted,
    activeDays: active.length,
    bestDay: best,
    projects: projectRows,
    languages: shares(languageMix[range]),
    tools: shares(toolMix[range]),
    steering: steering[range],
    tokens: tokenUse[range]
  };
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

// ---- snapshots ------------------------------------------------------------------------------

export interface Snapshot {
  date: string;
  at: string;
  project: string;
  branch: string;
  commit: string;
  filesChanged: number;
  window: string;
}

export const snapshots: Snapshot[] = [
  { date: '2026-11-21', at: '16:44', project: 'byte-sprites', branch: 'tray-menu', commit: '9f3c2ab', filesChanged: 4, window: '16:10–17:30' },
  { date: '2026-11-21', at: '11:58', project: 'hindsight', branch: 'sync-loop', commit: 'e41d07c', filesChanged: 7, window: '10:40–12:30' },
  { date: '2026-11-20', at: '15:12', project: 'hindsight', branch: 'main', commit: '0263af0', filesChanged: 3, window: '14:05–15:40' },
  { date: '2026-11-18', at: '19:30', project: 'portfolio-site', branch: 'copy', commit: '5b8e1f4', filesChanged: 2, window: '18:50–19:45' }
];

// ---- settings -------------------------------------------------------------------------------

export const connections = [
  { name: 'Claude Code', detail: 'Hooks installed', connected: true },
  { name: 'VS Code', detail: 'Typing and diff review', connected: true },
  { name: 'Browser extension', detail: 'Research on allowlisted dev sites', connected: false }
];

/** Today's recap as the daemon returns it, for the browser preview. */
export const recapToday = {
  date: today.date,
  human_seconds: today.handSeconds,
  ai_assisted_seconds: today.aiSeconds,
  unattended_seconds: today.awaySeconds,
  checkins: today.checkins,
  projects: [
    { project: 'hindsight', human_seconds: 90 * M, ai_assisted_seconds: 145 * M, unattended_seconds: 65 * M },
    { project: 'byte-sprites', human_seconds: 43 * M, ai_assisted_seconds: 37 * M, unattended_seconds: 0 },
    { project: null, human_seconds: 0, ai_assisted_seconds: 10 * M, unattended_seconds: 0 }
  ]
};
