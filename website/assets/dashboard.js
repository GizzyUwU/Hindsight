/*
 * The dashboard on the front page: the desktop app's pages (Home, Today, Projects, Recaps,
 * Snapshots, Settings) for whoever is signed in with Hack Club.
 *
 * The page asks the server who is signed in (GET /api/v1/me, the Hack Club Auth session
 * cookie). Signed out, the landing stays as it is and nothing here shows. Signed in, the
 * landing steps aside and this draws:
 *   - the official credited time from GET /api/v1/history (the server's own counting), and
 *   - everything else the app shows (timeline, prompts, commits, languages, tools, tokens,
 *     notes, snapshots) from GET /api/v1/rollups, every computer's days rolled up by the server
 *     with the same code the app uses.
 * Effort always comes from the official numbers, as in the app.
 *
 * Tabs never change the address: the page stays at /, and Back steps between tabs.
 */

const root = document.documentElement;
const shell = document.querySelector('.dash');
const SIGNED_IN_HINT = 'hs-signed-in';
const SLACK_HINT = 'hs-slack';
/** A picture belongs to the snapshot recorded within this long of it (the app's rule). */
const MATCH_MS = 5_000;
const DAY = 86_400_000;

const store = {
  get(k) { try { return localStorage.getItem(k); } catch { return null; } },
  set(k, v) { try { v === null ? localStorage.removeItem(k) : localStorage.setItem(k, v); } catch { /* private window */ } },
};

// ---- formatting --------------------------------------------------------------------------------

const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const pad = (n) => String(n).padStart(2, '0');
const isoOf = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const localDate = (s) => { const [y, m, d] = s.split('-').map(Number); return new Date(y, m - 1, d); };
const addDays = (s, n) => { const d = localDate(s); d.setDate(d.getDate() + n); return isoOf(d); };
const todayIso = () => isoOf(new Date());
const daysBetween = (a, b) => Math.round((localDate(b) - localDate(a)) / DAY);
const hhmm = (ms) => { const d = new Date(ms); return `${pad(d.getHours())}:${pad(d.getMinutes())}`; };
const clockMinutes = (s) => { const [h, m] = s.split(':').map(Number); return h * 60 + m; };

function dur(seconds) {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  const h = Math.floor(minutes / 60);
  return h > 0 ? `${h}h ${pad(minutes % 60)}m` : `${minutes % 60}m`;
}

const fmt = (s, o) => localDate(s).toLocaleDateString('en-GB', o);
const shortDay = (s) => fmt(s, { weekday: 'short', day: 'numeric', month: 'short' });
const formatDay = (s) => `${fmt(s, { weekday: 'long' })}, ${fmt(s, { day: 'numeric', month: 'long' })}`;
const longDate = (s) => fmt(s, { day: 'numeric', month: 'long' });
const plural = (n, w) => `${n.toLocaleString('en-GB')} ${w}${n === 1 ? '' : 's'}`;
const pct = (a, b) => (b > 0 ? Math.round((a / b) * 100) : null);
const ratio = (a, b) => (b > 0 ? a / b : null);
const tokensOf = (t) => (t ? t.input + t.output + t.cache_read + t.cache_write : 0);

function compactNumber(n) {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)}B`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${Math.round(n / 1e3)}K`;
  return String(n);
}

const dollars = (v) => (v < 10 ? `$${v.toFixed(2)}` : `$${Math.round(v).toLocaleString('en-US')}`);

function lastActive(ms) {
  if (!ms) return '–';
  const min = Math.round((Date.now() - ms) / 60000);
  if (min < 1) return 'Just now';
  if (min < 60) return `${min} min ago`;
  const days = daysBetween(isoOf(new Date(ms)), todayIso());
  if (days === 0) return `${Math.round(min / 60)} h ago`;
  if (days === 1) return 'Yesterday';
  if (days < 7) return new Date(ms).toLocaleDateString('en-GB', { weekday: 'long' });
  return new Date(ms).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
}

function sumMaps(maps) {
  const out = new Map();
  for (const m of maps) for (const [k, v] of Object.entries(m ?? {})) out.set(k, (out.get(k) ?? 0) + v);
  return [...out].map(([name, seconds]) => ({ name, seconds })).sort((a, b) => b.seconds - a.seconds);
}

// The top `n` of `shares`, where they're a share of `total` seconds. When some of `total` is in none
// of them (time with no language: a terminal, an agent chat, a file type nobody named), the last
// place goes to an "Other" row holding that and whatever ranked below, so the rows add up.
function withOther(shares, total, n = 6) {
  const named = shares.reduce((t, s) => t + s.seconds, 0);
  if (total - named < 60) return shares.slice(0, n);
  const top = shares.slice(0, n - 1);
  return [...top, { name: 'Other', seconds: total - top.reduce((t, s) => t + s.seconds, 0), other: true }];
}

const projectName = (p) => p ?? 'No project';

// ---- the model: official history + every computer's rollups, one day per entry -------------------

const zeroTokens = () => ({ input: 0, output: 0, cache_read: 0, cache_write: 0 });

const emptyProject = (project) => ({
  project, hand: 0, ai: 0, away: 0, prompts: 0, tasks: 0, reprompts: 0, commits: 0, languages: {}, tools: {},
  last_ts: null, ai_lines_checked: 0, ai_lines_kept: 0, rework_rounds: 0, agent_lines: 0, own_lines: 0,
  tokens: zeroTokens(), cost_usd: 0,
});

const emptyDay = (date) => ({
  date, hand: 0, ai: 0, away: 0, checkins: 0, projects: [], languages: {}, tools: {}, prompts: 0, tasks: 0,
  reprompts: 0, diffs_reviewed: 0, commits: 0, agent_seconds: 0, ai_lines_added: 0, tokens: zeroTokens(),
  cost_usd: 0, blocks: [], markers: [], first_ts: null, last_ts: null, ai_lines_checked: 0, ai_lines_kept: 0,
  rework_rounds: 0, agent_lines: 0, own_lines: 0, summary: null,
});

function buildModel(history, rollups) {
  const end = todayIso();
  const official = new Map((history.days ?? []).map((d) => [d.date, d]));
  const rolled = new Map((rollups?.days ?? []).map((d) => [d.date, d]));
  const summaries = new Map((history.summaries ?? []).map((s) => [s.date, s.text]));
  const kept = history.kept ?? null;

  const worked = [...official.values()].filter((d) => d.projects.some((p) => p.human_seconds + p.ai_assisted_seconds > 0)).map((d) => d.date).sort();
  const since = worked[0] ?? [...rolled.keys()].sort()[0] ?? end;
  const first = since > addDays(end, -370) ? since : addDays(end, -370);

  const days = [];
  for (let date = first; date <= end; date = addDays(date, 1)) {
    const r = rolled.get(date);
    const d = { ...emptyDay(date), ...(r ? structuredClone(r) : {}) };
    d.projects = d.projects.map((p) => ({ ...emptyProject(p.project), ...p }));
    // The server's credited time wins over what a rollup estimated.
    d.hand = d.ai = d.away = d.checkins = 0;
    for (const p of d.projects) p.hand = p.ai = p.away = 0;
    for (const op of official.get(date)?.projects ?? []) {
      let p = d.projects.find((x) => x.project === op.project);
      if (!p) { p = emptyProject(op.project); d.projects.push(p); }
      p.hand = op.human_seconds; p.ai = op.ai_assisted_seconds; p.away = op.unattended_seconds;
      d.hand += op.human_seconds; d.ai += op.ai_assisted_seconds; d.away += op.unattended_seconds;
      d.checkins += op.checkins;
    }
    if (kept) {
      d.ai_lines_checked = d.ai_lines_kept = 0;
      for (const p of d.projects) p.ai_lines_checked = p.ai_lines_kept = 0;
    }
    d.projects.sort((a, b) => b.hand + b.ai - (a.hand + a.ai));
    d.summary = summaries.get(date) ?? d.summary ?? null;
    days.push(d);
  }
  const byDate = new Map(days.map((d) => [d.date, d]));
  for (const k of kept ?? []) {
    const d = byDate.get(k.date);
    if (!d) continue;
    d.ai_lines_checked += k.lines; d.ai_lines_kept += k.kept;
    let p = d.projects.find((x) => x.project === k.project);
    if (!p) { p = emptyProject(k.project); d.projects.push(p); }
    p.ai_lines_checked += k.lines; p.ai_lines_kept += k.kept;
  }
  return { end, since, days, byDate, detailed: !!rollups };
}

const RANGES = [
  { id: '7d', label: '7 days', days: 7 },
  { id: '30d', label: '30 days', days: 30 },
  { id: 'all', label: 'All time', days: null },
];

function overview(m, rangeId) {
  const span = RANGES.find((r) => r.id === rangeId)?.days ?? null;
  const slice = span ? m.days.slice(-span) : m.days;
  const sum = (f, ds = slice) => ds.reduce((t, d) => t + f(d), 0);
  const hand = sum((d) => d.hand), ai = sum((d) => d.ai), away = sum((d) => d.away);
  const best = slice.reduce((b, d) => (d.hand + d.ai > (b ? b.hand + b.ai : 0) ? d : b), null);
  const proj = new Map();
  for (const d of slice) for (const p of d.projects) {
    const name = projectName(p.project);
    const row = proj.get(name) ?? { name, hand: 0, ai: 0 };
    row.hand += p.hand; row.ai += p.ai;
    proj.set(name, row);
  }
  const reprompts = (ds) => ratio(sum((d) => d.reprompts, ds), sum((d) => d.tasks, ds));
  const before = span ? m.days.slice(Math.max(0, m.days.length - 2 * span), m.days.length - span) : [];
  // Kept code is judged a week after it was written: look at lines from a week earlier.
  const keptWindow = span ? m.days.filter((d) => d.date >= addDays(m.end, -span - 6) && d.date <= addDays(m.end, -7)) : m.days;
  return {
    span, slice, hand, ai, away, counted: hand + ai,
    activeDays: slice.filter((d) => d.hand + d.ai > 0).length,
    bestDay: best,
    projects: [...proj.values()].filter((p) => p.hand + p.ai > 0),
    languages: withOther(sumMaps(slice.map((d) => d.languages)), hand + ai),
    tools: sumMaps(slice.map((d) => d.tools)).slice(0, 6),
    steering: {
      reprompts: reprompts(slice),
      repromptsBefore: before.length ? reprompts(before) : null,
      keptAi: pct(sum((d) => d.ai_lines_kept, keptWindow), sum((d) => d.ai_lines_checked, keptWindow)),
      checkins: sum((d) => d.checkins),
      ownCode: pct(sum((d) => d.own_lines), sum((d) => d.own_lines + d.agent_lines)),
      rework: sum((d) => d.rework_rounds),
    },
    tokens: sum((d) => tokensOf(d.tokens)),
    cost: sum((d) => d.cost_usd),
  };
}

function streaks(m) {
  let best = 0, run = 0;
  for (const d of m.days) { run = d.hand + d.ai > 0 ? run + 1 : 0; best = Math.max(best, run); }
  const sums = Array(7).fill(0), counts = Array(7).fill(0);
  for (const d of m.days) { const w = localDate(d.date).getDay(); sums[w] += d.hand + d.ai; counts[w] += 1; }
  const avg = sums.map((s, i) => s / Math.max(1, counts[i]));
  const top = avg.reduce((b, v, i, a) => (v > a[b] ? i : b), 0);
  return { current: run, best, weekday: new Date(2026, 10, 15 + top).toLocaleDateString('en-GB', { weekday: 'long' }), typical: avg[top] };
}

function byteLine(m) {
  const t = m.byDate.get(m.end), y = m.byDate.get(addDays(m.end, -1));
  const effort = t ? t.hand + t.ai : 0, before = y ? y.hand + y.ai : 0;
  const rate = (d) => (d && d.tasks ? d.reprompts / d.tasks : null);
  const rNow = rate(t), rThen = rate(y);
  const streak = streaks(m).current;
  if (effort === 0) return 'Nothing counted yet today. Your first prompt or keystroke starts the clock.';
  if (rNow !== null && rThen !== null && rThen > 0 && rNow <= rThen * 0.85) return `You reprompted ${Math.round((1 - rNow / rThen) * 100)}% less than yesterday. Good steering.`;
  if (before > 0 && effort > before) return `${dur(effort - before)} more effort than yesterday already.`;
  if (streak >= 3) return `${streak} days in a row. Keep it going.`;
  return `${dur(effort)} of effort so far today.`;
}

const timelineWeeks = (m) => Math.min(52, Math.max(4, Math.ceil((daysBetween(m.since, m.end) + 1) / 7)));

function projectList(m) {
  const per = new Map();
  for (const d of m.days) for (const p of d.projects) {
    const name = projectName(p.project);
    if (!per.has(name)) per.set(name, []);
    per.get(name).push({ ...p, date: d.date });
  }
  const weeks = timelineWeeks(m);
  const weekFrom = addDays(m.end, -6);
  return [...per].map(([name, rows]) => {
    const effort = (r) => r.hand + r.ai;
    const workedRows = rows.filter((r) => effort(r) > 0);
    const hand = rows.reduce((t, r) => t + r.hand, 0);
    const total = rows.reduce((t, r) => t + effort(r), 0);
    const bins = new Array(weeks).fill(0);
    for (const r of workedRows) { const i = weeks - 1 - Math.floor(daysBetween(r.date, m.end) / 7); if (i >= 0) bins[i] += effort(r) / 60; }
    const langs = sumMaps(rows.map((r) => r.languages)).slice(0, 2).map((x) => x.name);
    const tool = sumMaps(rows.map((r) => r.tools))[0]?.name;
    const lastDay = workedRows.at(-1)?.date;
    const lastTs = Math.max(0, ...rows.map((r) => r.last_ts ?? 0)) || (lastDay ? localDate(lastDay).getTime() + DAY / 2 : null);
    return {
      name, stack: [...langs, ...(tool ? [tool] : [])], totalSeconds: total,
      weekSeconds: workedRows.filter((r) => r.date >= weekFrom).reduce((t, r) => t + effort(r), 0),
      todaySeconds: workedRows.filter((r) => r.date === m.end).reduce((t, r) => t + effort(r), 0),
      weeks: bins.map(Math.round), handShare: total ? Math.round((hand / total) * 100) : 0,
      activeDays: new Set(workedRows.map((r) => r.date)).size, lastTs, lastActive: lastActive(lastTs),
    };
  }).filter((p) => p.totalSeconds > 0);
}

function projectDetail(m, name) {
  const mine = (x) => projectName(x.project) === name;
  const rows = m.days.map((d) => {
    const p = d.projects.find(mine);
    const checkins = d.markers.filter((k) => k.kind === 'checkin' && mine(k)).length;
    return { ...(p ?? emptyProject(name)), date: d.date, checkins, dayCost: d.cost_usd };
  });
  const log = [];
  for (let i = m.days.length - 1; i >= 0 && log.length < 60; i--) {
    const d = m.days[i];
    const dEnd = localDate(d.date).getTime() + DAY - 60_000;
    const timed = [
      ...d.blocks.filter(mine).map((b) => ({ ts: b.start, e: { kind: 'session', at: hhmm(b.start), end: hhmm(Math.min(b.end, dEnd)), seconds: b.counted ? b.seconds : Math.round((Math.min(b.end, dEnd) - b.start) / 1000), counted: b.counted, prompts: b.prompts } })),
      ...d.markers.filter(mine).map((k) => ({ ts: k.ts, e: { ...k, at: hhmm(k.ts) } })),
    ];
    if (!timed.length) continue;
    log.push({ date: d.date, seconds: rows[i].hand + rows[i].ai, entries: timed.sort((a, b) => a.ts - b.ts).map((t) => t.e) });
  }
  if (!log.length && !rows.some((r) => r.hand + r.ai + r.away > 0)) return null;
  return { name, rows, log, lastTs: Math.max(0, ...rows.map((r) => r.last_ts ?? 0)) || null };
}

function factsLine(d) {
  const top = d.projects.filter((p) => p.hand + p.ai > 0).slice(0, 2);
  const parts = [
    top.map((p) => `${dur(p.hand + p.ai)} on ${projectName(p.project)}`).join(', '),
    d.prompts ? plural(d.prompts, 'prompt') : '',
    d.commits ? plural(d.commits, 'commit') : '',
  ].filter(Boolean);
  return parts.length ? `${parts.join(', ')}.` : 'A little time counted.';
}

function recaps(m, from, to) {
  const out = [];
  for (let date = to < m.end ? to : m.end; date >= from && date >= m.since; date = addDays(date, -1)) {
    const d = m.byDate.get(date);
    const effort = d ? d.hand + d.ai : 0;
    out.push({
      date, hand: d?.hand ?? 0, ai: d?.ai ?? 0, away: d?.away ?? 0, checkins: d?.checkins ?? 0,
      projects: (d?.projects ?? []).filter((p) => p.hand + p.ai > 0).map((p) => ({ name: projectName(p.project), seconds: p.hand + p.ai })).sort((a, b) => b.seconds - a.seconds),
      summary: !d || effort === 0 ? 'Nothing tracked.' : (d.summary ?? factsLine(d)),
    });
  }
  return out.reverse();
}

function snapshots(m) {
  return m.days.flatMap((d) => d.markers.filter((k) => k.kind === 'snapshot').map((k) => {
    const block = d.blocks.find((b) => b.counted && b.start <= k.ts + 60_000 && b.end >= k.ts - 60_000);
    const picture = state.pictures.find((t) => Math.abs(t - k.ts) < MATCH_MS) ?? null;
    return { date: d.date, at: hhmm(k.ts), ts: k.ts, picture, project: projectName(k.project), branch: k.branch ?? '', commit: k.commit ?? '', files: k.files_changed ?? 0, window: block ? `${hhmm(block.start)}–${hhmm(block.end)}` : '–' };
  })).sort((a, b) => b.ts - a.ts);
}

// ---- shared pieces ------------------------------------------------------------------------------

const ICON = {
  back: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M13 8H3M7 4 3 8l4 4"/></svg>',
  arrow: '<svg class="ds-chev" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 8h10M9 4l4 4-4 4"/></svg>',
  left: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 3.5 5.5 8l4.5 4.5"/></svg>',
  right: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 3.5 10.5 8 6 12.5"/></svg>',
  glass: '<svg class="ds-glass" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><circle cx="9" cy="9" r="5.5"/><path d="m13.2 13.2 3.3 3.3"/></svg>',
};

const segmented = (label, items, current, attr) => `<div class="ds-seg" role="group" aria-label="${esc(label)}">${items.map((i) => `<button type="button" ${attr}="${i.id}" aria-pressed="${i.id === current}">${esc(i.label)}</button>`).join('')}</div>`;

const head = (eyebrow, title, actions = '') => `<header class="ds-head"><div><span class="ds-eyebrow">${eyebrow}</span><h1 class="ds-title">${esc(title)}</h1></div>${actions ? `<div class="ds-actions">${actions}</div>` : ''}</header>`;

const projectLink = (name, inner = esc(name)) => (name === 'No project' ? `<span class="ds-none">${inner}</span>` : `<button type="button" class="ds-plink" data-project="${esc(name)}">${inner}</button>`);

function bars(rows, { limit = 6 } = {}) {
  const sorted = rows.filter((r) => r.hand + r.ai > 0).sort((a, b) => b.hand + b.ai - (a.hand + a.ai));
  if (!sorted.length) return '<p class="ds-empty">No effort yet. Projects show up here as you work.</p>';
  const shown = sorted.slice(0, limit);
  const max = Math.max(1, ...shown.map((r) => r.hand + r.ai));
  const more = sorted.length - shown.length;
  return `<ul class="ds-bars" data-hover-list>${shown.map((r, i) => {
    const total = r.hand + r.ai;
    return `<li style="--i:${i}"${r.name !== 'No project' ? ' class="linked"' : ''}>
      <span class="ds-bars__name">${projectLink(r.name)}<span class="ds-bars__share">${Math.round((r.hand / total) * 100)}% hands-on</span></span>
      <span class="ds-bars__track"><span class="ds-bars__bar" style="width:${(total / max) * 100}%" role="img" aria-label="${dur(r.hand)} hands-on, ${dur(r.ai)} watching">${r.hand > 0 ? `<span class="hand" style="flex-grow:${r.hand}"></span>` : ''}${r.ai > 0 ? `<span class="ai" style="flex-grow:${r.ai}"></span>` : ''}</span></span>
      <span class="ds-bars__dur mono">${dur(total)}</span></li>`;
  }).join('')}</ul>${more > 0 ? `<button type="button" class="ds-pill" data-go="projects">Show all ${sorted.length} ${ICON.right}</button>` : ''}`;
}

function donut(hand, ai, away, size = 168) {
  const R = 50, C = 2 * Math.PI * R, total = hand + ai + away, counted = hand + ai;
  const p = (v) => (counted ? Math.round((v / counted) * 100) : 0);
  const slices = [
    { key: 'hand', label: 'Hands-on', value: hand, note: `${p(hand)}% of effort`, sw: 'dk-hand' },
    { key: 'ai', label: 'Watching', value: ai, note: `${p(ai)}% of effort`, sw: 'dk-ai' },
    { key: 'away', label: 'Unattended', value: away, note: 'Not counted', sw: 'dk-away' },
  ];
  const shown = slices.filter((s) => s.value > 0);
  const gap = shown.length > 1 ? 1.6 : 0;
  let off = 0;
  const arcs = shown.map((s) => {
    const len = (s.value / total) * C;
    const a = `<circle cx="60" cy="60" r="${R}" class="seg seg--${s.key}" data-k="${s.key}"${s.key === 'away' ? ' style="stroke:url(#ds-hatch)"' : ''} stroke-dasharray="${Math.max(len - gap, 0.5)} ${C}" stroke-dashoffset="${-off}" transform="rotate(-90 60 60)"/>`;
    off += len;
    return a;
  }).join('');
  return `<div class="ds-donut" data-donut style="--size:${size}px" data-total="${counted}">
    <div class="ds-donut__ring">
      <svg viewBox="0 0 120 120" role="img" aria-label="${dur(hand)} hands-on, ${dur(ai)} watching, ${dur(away)} unattended">
        <defs><pattern id="ds-hatch" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="5" height="5" class="hatch-bg"/><line x1="0" y1="0" x2="0" y2="5" class="hatch-line"/></pattern></defs>
        <circle cx="60" cy="60" r="${R}" class="track"/>${arcs}
      </svg>
      <div class="ds-donut__centre" aria-hidden="true"><span class="ds-donut__value">${dur(counted)}</span><span class="ds-donut__what">effort</span></div>
    </div>
    <ul class="ds-legend">${slices.map((s) => `<li class="${s.key === 'away' ? 'away' : ''}" data-k="${s.key}" data-v="${s.value}" data-label="${s.label}"><span class="sw ${s.sw}" aria-hidden="true"></span><span class="ds-legend__label">${s.label}<span class="ds-legend__note">${s.note}</span></span><span class="ds-legend__dur mono">${dur(s.value)}</span></li>`).join('')}</ul>
  </div>`;
}

function ranks(rows, total, none = 'Nothing counted in this range.') {
  if (!rows.length) return `<p class="ds-sub">${none}</p>`;
  const peak = Math.max(1, ...rows.map((r) => r.seconds));
  const share = (s) => (total ? Math.round((s / total) * 100) : 0);
  return `<ul class="ds-ranks">${rows.map((r, i) => `<li${i === 0 ? ' class="first"' : ''}><span class="ds-ranks__name">${esc(r.name)}</span><span class="ds-ranks__track"><span class="ds-ranks__bar" style="width:${(r.seconds / peak) * 100}%"></span></span><span class="ds-ranks__pct mono">${share(r.seconds)}%</span><span class="ds-ranks__dur mono">${dur(r.seconds)}</span></li>`).join('')}</ul>`;
}

function calendar(days, from) {
  const end = todayIso();
  const byDate = new Map(days.map((d) => [d.date, d.hand + d.ai]));
  const tracking = days.find((d) => d.hand + d.ai > 0)?.date ?? days[0]?.date ?? end;
  // One square per day since tracking started, as in the app.
  let first = tracking; while (localDate(first).getDay() !== 1) first = addDays(first, -1);
  const weeks = [];
  for (let d = first; d <= end || localDate(d).getDay() !== 1; d = addDays(d, 1)) {
    if (localDate(d).getDay() === 1) weeks.push([]);
    const s = byDate.get(d) ?? 0, h = s / 3600;
    weeks.at(-1).push({ date: d, seconds: s, future: d > end, tracked: d >= tracking && byDate.has(d), level: !s ? 0 : h < 1 ? 1 : h < 2 ? 2 : h < 3.5 ? 3 : 4 });
  }
  const months = weeks.map((w) => { const f = w.find((c) => c.date.endsWith('-01')); return f ? fmt(f.date, { month: 'short' }) : ''; });
  const counted = days.filter((d) => d.hand + d.ai > 0).length;
  const since = daysBetween(tracking, end) + 1;
  const cells = [];
  ['Mon', '', 'Wed', '', 'Fri', '', ''].forEach((label, row) => {
    cells.push(`<span class="ds-cal__wd">${label}</span>`);
    for (const w of weeks) {
      const c = w[row];
      if (c && !c.future && c.tracked) cells.push(`<span class="ds-day l${c.level}${from && c.date < from ? ' out' : ''}" data-d="${c.date}" data-s="${c.seconds}"></span>`);
      else cells.push(`<span class="ds-day blank${c && !c.future ? ' before' : ''}"></span>`);
    }
  });
  const idle = `<b>${counted}</b> of ${since} days with counted time`;
  return `<div class="ds-cal" data-cal data-idle="${esc(idle)}">
    <div class="ds-cal__scroll"><div class="ds-cal__grid" style="--weeks:${weeks.length}" role="img" aria-label="${counted} days with counted time since ${shortDay(tracking)}"><span></span>${months.map((mo) => `<span class="ds-cal__mo">${mo}</span>`).join('')}${cells.join('')}</div></div>
    <div class="ds-cal__foot"><span class="ds-cal__readout" aria-live="polite">${idle}</span><span class="ds-cal__scale" aria-hidden="true">Less ${[0, 1, 2, 3, 4].map((l) => `<span class="ds-day l${l}"></span>`).join('')} More</span></div>
  </div>`;
}

/** Small effort columns inside a dark panel: a day each, or a week each past two months. */
function effortColumns(days) {
  const byWeek = days.length > 62;
  let buckets = days.map((d) => ({ date: d.date, hand: d.hand, ai: d.ai, away: d.away, label: shortDay(d.date) }));
  if (byWeek) {
    const w = [];
    for (const d of buckets) {
      const mon = addDays(d.date, -((localDate(d.date).getDay() + 6) % 7));
      if (!w.length || w.at(-1).date !== mon) w.push({ date: mon, hand: 0, ai: 0, away: 0, label: `Week of ${fmt(mon, { day: 'numeric', month: 'short' })}` });
      const b = w.at(-1); b.hand += d.hand; b.ai += d.ai; b.away += d.away;
    }
    buckets = w;
  }
  const peak = Math.max(1, ...buckets.map((b) => b.hand + b.ai + b.away));
  const busiest = buckets.reduce((b, x) => (x.hand + x.ai > (b ? b.hand + b.ai : 0) ? x : b), null);
  const idle = busiest ? `Busiest ${byWeek ? 'week' : 'day'}: <b>${esc(busiest.label)}</b>, ${dur(busiest.hand + busiest.ai)}` : '<span class="muted">Nothing counted in this range</span>';
  return `<div class="ds-ecols" data-ecols data-idle="${esc(idle)}">
    <p class="ds-ecols__read" aria-live="polite">${idle}</p>
    <div class="ds-ecols__cols${buckets.length > 20 ? ' dense' : ''}" role="img" aria-label="Effort per ${byWeek ? 'week' : 'day'}">${buckets.map((b, i) => {
      const t = b.hand + b.ai + b.away;
      return `<span class="ds-ecol" data-read="${esc(`<b>${esc(b.label)}</b>, ${dur(b.hand + b.ai)}${b.away ? ` · ${dur(b.away)} unattended` : ''}`)}">${t === 0 ? '<span class="zero"></span>' : `<span class="stack" style="height:${(t / peak) * 100}%;--i:${i}">${b.away ? `<span class="away dk-hatched" style="flex-grow:${b.away}"></span>` : ''}${b.ai ? `<span class="ai" style="flex-grow:${b.ai}"></span>` : ''}${b.hand ? `<span class="hand" style="flex-grow:${b.hand}"></span>` : ''}</span>`}</span>`;
    }).join('')}</div>
    <div class="ds-ecols__axis mono" aria-hidden="true"><span>${esc(buckets[0] ? (byWeek ? fmt(buckets[0].date, { day: 'numeric', month: 'short' }) : shortDay(buckets[0].date)) : '')}</span><span>${byWeek ? 'This week' : 'Today'}</span></div>
  </div>`;
}

// ---- views ------------------------------------------------------------------------------------

const state = {
  me: null, model: null, error: null, tab: 'home',
  homeRange: '7d', project: null, projectRange: '30d', query: '', sort: store.get('projects.sort') || 'recent',
  recapUnit: 'week', recapOffset: 0, snapView: 'day', snapProject: null,
  slack: null, pictures: [], viewing: null,
};

function greeting() {
  const h = new Date().getHours();
  return h < 5 ? 'Up late' : h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening';
}

/** Your Slack name, as the app shows it; your username until (or unless) Slack answers. */
const shownName = () => state.slack?.display_name?.trim() || state.me.username;
const firstName = () => shownName().split(/\s+/)[0];

function homeView(m) {
  const o = overview(m, state.homeRange);
  const st = streaks(m);
  const handPct = o.counted ? Math.round((o.hand / o.counted) * 100) : 0;
  const top = (xs) => xs.reduce((a, b) => (b.seconds > (a?.seconds ?? 0) ? b : a), null);
  const topProject = top(o.projects.map((p) => ({ name: p.name, seconds: p.hand + p.ai })));
  const topLanguage = top(o.languages.filter((l) => !l.other)), topTool = top(o.tools);
  const share = (s) => (o.counted ? Math.round((s / o.counted) * 100) : 0);
  const period = state.homeRange === 'all' ? `Since ${longDate(m.since)}` : `${fmt(o.slice[0].date, { weekday: 'short', day: 'numeric', month: 'short' })} to today`;
  const s = o.steering;
  const trend = s.reprompts === null || s.repromptsBefore === null || s.reprompts === s.repromptsBefore ? '' : `${s.reprompts < s.repromptsBefore ? '↓' : '↑'} from ${s.repromptsBefore.toFixed(1)}`;
  const fact = (dt, dd, sub) => `<div><dt>${dt}</dt><dd class="ds-fact">${dd}</dd><dd class="ds-fact-sub mono">${sub}</dd></div>`;
  return `${head(period, `${greeting()}, ${firstName()}`, segmented('Date range', RANGES, state.homeRange, 'data-home-range'))}
  <section class="ds-hero" aria-labelledby="ds-hero-label">
    <div class="ds-hero__total">
      <span class="ds-hero__label" id="ds-hero-label">Effort, ${esc(RANGES.find((r) => r.id === state.homeRange).label.toLowerCase())}</span>
      <span class="ds-hero__value">${dur(o.counted)}</span>
      <span class="ds-split ds-hero__split" role="img" aria-label="${handPct}% hands-on, ${100 - handPct}% watching"><span class="hand" style="flex-grow:${o.hand}"></span><span class="ai" style="flex-grow:${o.ai}"></span></span>
      <span class="ds-hero__key"><span><i class="dk-hand"></i>${handPct}% hands-on</span><span><i class="dk-ai"></i>${100 - handPct}% watching</span></span>
    </div>
    <dl class="ds-facts">
      ${fact('Top project', esc(topProject?.name ?? '–'), topProject ? dur(topProject.seconds) : 'nothing counted yet')}
      ${fact('Top language', esc(topLanguage?.name ?? '–'), topLanguage ? `${share(topLanguage.seconds)}% of counted` : '–')}
      ${fact('Top tool', esc(topTool?.name ?? '–'), topTool ? `${share(topTool.seconds)}% of counted` : '–')}
      ${fact('Best day', o.bestDay ? shortDay(o.bestDay.date) : '–', o.bestDay ? dur(o.bestDay.hand + o.bestDay.ai) : '–')}
    </dl>
  </section>
  <div class="ds-duo">
    <section class="ds-card" aria-labelledby="h-proj"><div class="ds-card__head"><h2 id="h-proj" class="ds-card__title">Projects</h2><span class="ds-key" aria-hidden="true"><i class="dk-hand"></i>Hands-on <i class="dk-ai"></i>Watching</span></div>${bars(o.projects)}</section>
    <section class="ds-card" aria-labelledby="h-split"><div class="ds-card__head"><div><h2 id="h-split" class="ds-card__title">Where the time went</h2><span class="ds-sub">${o.activeDays} active day${o.activeDays === 1 ? '' : 's'}, ${dur(o.activeDays ? o.counted / o.activeDays : 0)} on each</span></div></div>${donut(o.hand, o.ai, o.away)}</section>
  </div>
  <div class="ds-duo ds-duo--even">
    <section class="ds-card" aria-labelledby="h-lang"><div class="ds-card__head"><h2 id="h-lang" class="ds-card__title ds-card__title--sm">Languages</h2></div>${ranks(o.languages, o.counted)}</section>
    <section class="ds-card" aria-labelledby="h-tools"><div class="ds-card__head"><h2 id="h-tools" class="ds-card__title ds-card__title--sm">Tools</h2></div>${ranks(o.tools, o.counted)}</section>
  </div>
  <div class="ds-duo ds-duo--cal">
    <section class="ds-card" aria-labelledby="h-cal"><div class="ds-card__head"><h2 id="h-cal" class="ds-card__title">Every day</h2></div>${calendar(m.days, state.homeRange === 'all' ? null : o.slice[0].date)}</section>
    <section class="ds-card ds-habits" aria-labelledby="h-habits"><div class="ds-card__head"><h2 id="h-habits" class="ds-card__title ds-card__title--sm">Habits</h2></div>
      <div class="ds-streak"><span class="ds-streak__value">${st.current}</span><span class="ds-streak__label">day${st.current === 1 ? '' : 's'} in a row</span></div>
      <dl class="ds-kv"><div><dt>Longest run</dt><dd class="mono">${plural(st.best, 'day')}</dd></div><div><dt>Busiest day</dt><dd>${st.typical ? `${st.weekday}s` : '–'}</dd></div><div><dt>Typical ${st.weekday}</dt><dd class="mono">${dur(st.typical)}</dd></div></dl>
    </section>
  </div>
  <div class="ds-duo ds-duo--even">
    <section class="ds-card" aria-labelledby="h-steer"><div class="ds-card__head"><h2 id="h-steer" class="ds-card__title ds-card__title--sm">How you steer</h2></div>
      <div class="ds-lead" title="Prompts after the first, per agent session"><span class="ds-lead__value">${s.reprompts === null ? '–' : s.reprompts.toFixed(1)}</span><span class="ds-lead__label">reprompts per session${trend ? ` <span class="ds-trend">${trend}</span>` : ''}</span></div>
      <dl class="ds-kv">
        <div title="AI-written lines still there a week later"><dt>AI code kept</dt><dd class="mono">${s.keptAi === null ? '–' : `${s.keptAi}%`}</dd></div>
        <div title="Share of committed lines you typed yourself"><dt>Code by you</dt><dd class="mono">${s.ownCode === null ? '–' : `${s.ownCode}%`}</dd></div>
        <div title="Times you sent a file back to the agent"><dt>Rework rounds</dt><dd class="mono">${s.rework}</dd></div>
        <div title="Check-ins answered for Byte"><dt>Check-ins</dt><dd class="mono">${s.checkins}</dd></div>
      </dl>
    </section>
    <section class="ds-card" aria-labelledby="h-tokens"><div class="ds-card__head"><h2 id="h-tokens" class="ds-card__title ds-card__title--sm">Tokens and cost</h2></div>
      ${o.tokens === 0 ? '<p class="ds-sub">No agent tokens in this range.</p>' : `<div class="ds-lead"><span class="ds-lead__value">${dollars(o.cost)}</span><span class="ds-lead__label">at API prices</span></div>`}
      <dl class="ds-kv"><div><dt>Tokens</dt><dd class="mono">${compactNumber(o.tokens)}</dd></div><div><dt>Per active day</dt><dd class="mono">${dollars(o.activeDays ? o.cost / o.activeDays : 0)}</dd></div></dl>
    </section>
  </div>`;
}

function timeline(d) {
  const dayEnd = localDate(d.date).getTime() + DAY - 60_000;
  const sessions = d.blocks.map((b) => ({ start: hhmm(b.start), end: hhmm(Math.min(b.end, dayEnd)), counted: b.counted, task: b.prompts ? plural(b.prompts, 'prompt') : 'At the computer', project: b.project, seconds: b.seconds }));
  if (!sessions.length) return '<p class="ds-empty">Nothing on the timeline yet.</p>';
  const now = hhmm(Date.now());
  const starts = sessions.map((s) => clockMinutes(s.start)), ends = [...sessions.map((s) => clockMinutes(s.end)), clockMinutes(now)];
  const firstH = Math.floor(Math.min(...starts) / 60);
  const lastH = Math.min(24, Math.max(firstH + 6, Math.ceil(Math.max(...ends) / 60) + 1));
  const span = (lastH - firstH) * 60;
  const x = (min) => ((min - firstH * 60) / span) * 100;
  const hours = Array.from({ length: lastH - firstH + 1 }, (_, i) => firstH + i);
  const blocks = sessions.map((s) => ({ ...s, left: x(clockMinutes(s.start)), width: x(clockMinutes(s.end)) - x(clockMinutes(s.start)) }));
  const nowX = x(clockMinutes(now));
  const label = (k) => (k.kind === 'commit' ? `Commit${k.commit ? ` ${k.commit}` : ''}${k.by_agent ? ' (agent)' : ''}` : k.kind === 'note' ? 'Note' : k.kind === 'snapshot' ? 'Snapshot' : 'Check-in');
  return `<div class="ds-tl" data-tl>
    <div class="ds-tl__legend" aria-hidden="true"><span><i class="ds-tl__key counted"></i>Effort</span><span><i class="ds-tl__key dk-hatched"></i>Unattended, not counted</span><span><i class="ds-tl__key checkin"></i>Check-in</span><span><i class="ds-tl__key commit"></i>Commit</span></div>
    <div class="ds-tl__plot">
      <div class="ds-tl__axis mono" aria-hidden="true">${hours.map((h, i) => `<span class="${i % 2 ? 'odd' : ''}${i === 0 ? ' first' : ''}${i === hours.length - 1 ? ' last' : ''}" style="left:${(i / (hours.length - 1)) * 100}%">${pad(h)}</span>`).join('')}</div>
      <div class="ds-tl__track" role="img" aria-label="${dur(blocks.filter((b) => b.counted).reduce((t, b) => t + b.seconds, 0))} counted between ${sessions[0].start} and ${sessions.at(-1).end}. Details in the list below.">
        ${hours.map((_, i) => `<span class="ds-tl__grid" style="left:${(i / (hours.length - 1)) * 100}%"></span>`).join('')}
        ${blocks.map((b, i) => `<span class="ds-tl__block${b.counted ? ' counted' : ' dk-hatched'}" data-i="${i}" style="left:${b.left}%;width:calc(${b.width}% - 2px)">${b.counted && b.width > 7 ? `<span class="mono">${dur(b.seconds)}</span>` : ''}</span>`).join('')}
        ${d.date === todayIso() && nowX <= 100 ? `<span class="ds-tl__now" style="left:${nowX}%"></span>` : ''}
      </div>
      <div class="ds-tl__rail" aria-hidden="true">${d.markers.map((k) => `<span class="ds-tl__mark ${k.kind === 'commit' ? 'commit' : 'checkin'}" style="left:${x(clockMinutes(hhmm(k.ts)))}%" title="${hhmm(k.ts)} · ${esc(label(k))}"></span>`).join('')}</div>
    </div>
    <ol class="ds-tl__list" aria-label="Sessions today">${blocks.map((b, i) => `<li data-i="${i}" class="${b.counted ? '' : 'away'}"><i class="ds-tl__chip${b.counted ? ' counted' : ' dk-hatched'}" aria-hidden="true"></i><span class="mono">${b.start}–${b.end}</span><span class="what">${b.counted ? esc(b.task) : 'Unattended, you were away'}</span><span class="proj">${esc(projectName(b.project))}</span><span class="mono dur">${dur(b.seconds)}${b.counted ? '' : '<span class="sr-only">, not counted</span>'}</span></li>`).join('')}</ol>
  </div>`;
}

function todayView(m) {
  const d = m.byDate.get(m.end) ?? emptyDay(m.end);
  const counted = d.blocks.filter((b) => b.counted).reduce((t, b) => t + b.seconds, 0);
  const notes = d.markers.filter((k) => k.text);
  return `${head(formatDay(m.end), 'Today')}
  <div class="ds-duo ds-duo--today">
    <section class="ds-card" aria-labelledby="t-time"><div class="ds-card__head"><h2 id="t-time" class="ds-card__title">Time today</h2></div>${donut(d.hand, d.ai, d.away, 176)}</section>
    <section class="ds-card" aria-labelledby="t-proj"><div class="ds-card__head"><h2 id="t-proj" class="ds-card__title">Projects today</h2><span class="ds-key" aria-hidden="true"><i class="dk-hand"></i>Hands-on <i class="dk-ai"></i>Watching</span></div>${bars(d.projects.map((p) => ({ name: projectName(p.project), hand: p.hand, ai: p.ai })))}</section>
  </div>
  <div class="ds-duo ds-duo--tl">
    <section class="ds-card" aria-labelledby="t-tl"><div class="ds-card__head"><div class="ds-titlegroup"><h2 id="t-tl" class="ds-card__title">Timeline</h2><span class="mono ds-counted">${dur(counted)} counted</span></div></div>
      ${m.detailed ? timeline(d) : '<p class="ds-empty">Loading the timeline…</p>'}
      <dl class="ds-stats"><div><dt>prompts</dt><dd>${d.prompts}</dd></div><div><dt>diffs reviewed</dt><dd>${d.diffs_reviewed}</dd></div><div><dt>check-ins</dt><dd>${d.checkins}</dd></div><div><dt>commits</dt><dd>${d.commits}</dd></div><div><dt>agent running</dt><dd>${dur(d.agent_seconds)}</dd></div></dl>
    </section>
    <section class="ds-card ds-byte" aria-labelledby="t-notes">
      <div class="ds-byte__line"><img src="img/byte-happy.png" alt="" width="88" height="84"><p>${esc(byteLine(m))}</p></div>
      <div><h2 id="t-notes" class="ds-byte__title">Your notes today</h2>
        ${notes.length ? `<ul class="ds-notes">${notes.map((n) => `<li><span class="mono">${hhmm(n.ts)}</span><span>${esc(n.text)}</span></li>`).join('')}</ul>` : '<p class="ds-empty">No notes yet. Write them from Byte’s popup in the app.</p>'}
      </div>
    </section>
  </div>`;
}

function projectsView(m) {
  const all = projectList(m);
  const since = fmt(m.since, { day: 'numeric', month: 'long', year: 'numeric' });
  const sorts = [{ id: 'recent', label: 'Recent' }, { id: 'time', label: 'Most time' }, { id: 'name', label: 'A–Z' }];
  return `${head(`${plural(all.length, 'project')} since ${since}`, 'Projects')}
  ${all.length === 0 ? '<p class="ds-empty">Projects show up here once something counts.</p>' : `<section class="ds-card" aria-label="All projects">
    <div class="ds-tools">
      <div class="ds-search">${ICON.glass}<label class="sr-only" for="ds-search">Search projects</label><input id="ds-search" type="search" placeholder="Name, language or tool" autocomplete="off" spellcheck="false" value="${esc(state.query)}"><kbd aria-hidden="true">/</kbd></div>
      ${segmented('Sort projects', sorts, state.sort, 'data-sort')}
    </div>
    <p class="sr-only" role="status" data-match-status></p>
    <div data-plist>${projectRows(m, all)}</div>
  </section>`}`;
}

function projectRows(m, all) {
  const q = state.query.trim().toLowerCase();
  const list = (q ? all.filter((p) => p.name.toLowerCase().includes(q) || p.stack.some((s) => s.toLowerCase().includes(q))) : all)
    .sort(state.sort === 'time' ? (a, b) => b.totalSeconds - a.totalSeconds : state.sort === 'name' ? (a, b) => a.name.localeCompare(b.name) : (a, b) => (b.lastTs ?? 0) - (a.lastTs ?? 0) || b.totalSeconds - a.totalSeconds);
  if (!list.length) return `<div class="ds-nomatch"><p>No project matches “${esc(state.query.trim())}”.</p><button class="btn btn--secondary" type="button" data-clear-search>Clear the search</button></div>`;
  const idle = (p) => (p.lastTs ? daysBetween(isoOf(new Date(p.lastTs)), m.end) : Infinity);
  const groups = state.sort !== 'recent' ? [{ label: state.sort === 'time' ? 'By total time' : 'By name', items: list }] : [
    { label: 'This week', items: list.filter((p) => idle(p) < 7) },
    { label: 'This month', items: list.filter((p) => idle(p) >= 7 && idle(p) < 30) },
    { label: 'Earlier', items: list.filter((p) => idle(p) >= 30) },
  ].filter((g) => g.items.length);
  const weeks = timelineWeeks(m);
  const peak = Math.max(1, ...list.flatMap((p) => p.weeks));
  const fromLabel = fmt(addDays(m.end, -weeks * 7 + 1), { day: 'numeric', month: 'short' });
  const mark = (name) => {
    const at = q ? name.toLowerCase().indexOf(q) : -1;
    return at < 0 ? esc(name) : `${esc(name.slice(0, at))}<mark>${esc(name.slice(at, at + q.length))}</mark>${esc(name.slice(at + q.length))}`;
  };
  return `<div class="ds-plist">
    <div class="ds-prow ds-prow--head" aria-hidden="true"><span>Project</span><span>Weekly since ${fromLabel}</span><span class="num">Last 7 days</span><span class="num">Total</span><span class="num">Last active</span></div>
    ${groups.map((g) => `<section class="ds-pgroup" aria-label="${g.label}, ${plural(g.items.length, 'project')}"><h3 class="ds-pgroup__title">${g.label} <span class="mono">${g.items.length}</span></h3><ul>${g.items.map((p) => {
      const linked = p.name !== 'No project';
      return `<li class="ds-prow${linked ? ' linked' : ''}">
        <span class="who">${linked ? `<button type="button" class="ds-prow__link" data-project="${esc(p.name)}">${mark(p.name)}</button>` : `<b class="ds-none">${esc(p.name)}</b>`}${p.stack.length ? `<span class="stack">${esc(p.stack.join(' · '))}</span>` : ''}</span>
        <span class="weeks" role="img" aria-label="${plural(p.activeDays, 'active day')}">${p.weeks.map((w, i) => `<span class="wk${w === 0 ? ' empty' : ''}${i === weeks - 1 ? ' now' : ''}" style="height:${w === 0 ? 2 : Math.max(3, (w / peak) * 24)}px" title="Week of ${fmt(addDays(m.end, -(weeks - i) * 7 + 1), { day: 'numeric', month: 'short' })}: ${dur(w * 60)}"></span>`).join('')}</span>
        <span class="num mono${p.weekSeconds ? '' : ' zero'}">${p.weekSeconds ? dur(p.weekSeconds) : '–'}</span>
        <span class="num total"><span class="mono">${dur(p.totalSeconds)}</span><span class="ds-split" title="${p.handShare}% hands-on, ${100 - p.handShare}% watching"><span class="hand" style="flex-grow:${p.handShare}"></span><span class="ai" style="flex-grow:${100 - p.handShare}"></span></span></span>
        <span class="num last"><span class="when">${esc(p.lastActive)}${linked ? ICON.arrow : ''}</span>${p.todaySeconds ? `<span class="today mono">${dur(p.todaySeconds)} today</span>` : ''}</span>
      </li>`;
    }).join('')}</ul></section>`).join('')}
  </div>`;
}

function projectView(m) {
  const name = state.project;
  const p = projectDetail(m, name);
  const back = `<button type="button" class="ds-back" data-go="projects">${ICON.back}Projects</button>`;
  if (!p) return `<header class="ds-head"><div>${back}<h1 class="ds-title">${esc(name)}</h1></div></header><section class="ds-card"><h2 class="ds-card__title ds-card__title--sm">Nothing recorded for ${esc(name)}</h2><p class="ds-sub">No time counted on this project yet.</p></section>`;
  const span = RANGES.find((r) => r.id === state.projectRange)?.days ?? null;
  const firstWork = p.rows.findIndex((r) => r.hand + r.ai > 0);
  const slice = span ? p.rows.slice(-span) : p.rows.slice(Math.max(0, firstWork));
  const sum = (f, rs = slice) => rs.reduce((t, r) => t + f(r), 0);
  const hand = sum((r) => r.hand), ai = sum((r) => r.ai), away = sum((r) => r.away), counted = hand + ai;
  const activeDays = slice.filter((r) => r.hand + r.ai > 0).length;
  const keptRows = span ? p.rows.filter((r) => r.date >= addDays(m.end, -span - 6) && r.date <= addDays(m.end, -7)) : p.rows;
  const own = sum((r) => r.own_lines), agent = sum((r) => r.agent_lines);
  const tokens = sum((r) => tokensOf(r.tokens)), cost = sum((r) => r.cost_usd ?? 0);
  const reprompts = ratio(sum((r) => r.reprompts), sum((r) => r.tasks));
  const kept = pct(sum((r) => r.ai_lines_kept, keptRows), sum((r) => r.ai_lines_checked, keptRows));
  const ownPct = pct(own, own + agent);
  const handPct = counted ? Math.round((hand / counted) * 100) : 0;
  const langs = sumMaps(p.rows.map((r) => r.languages));
  const tool = sumMaps(p.rows.map((r) => r.tools))[0]?.name;
  const stack = [...langs.slice(0, 2).map((s) => s.name), ...(tool ? [tool] : [])].join(' · ');
  const lines = (n) => plural(n, 'line');
  const rangeLabel = RANGES.find((r) => r.id === state.projectRange).label.toLowerCase();
  return `<header class="ds-head"><div class="ds-titlecol">${back}<h1 class="ds-title">${esc(name)}</h1>
      <p class="ds-meta">${stack ? `<span class="mono">${esc(stack)}</span>` : ''}<span>${firstWork >= 0 ? `Since ${longDate(p.rows[firstWork].date)}` : 'Nothing counted yet'} · last active ${esc(lastActive(p.lastTs).toLowerCase())}</span></p></div>
    <div class="ds-actions">${segmented('Date range', RANGES, state.projectRange, 'data-project-range')}</div></header>
  <section class="ds-hero ds-hero--project" aria-labelledby="p-hero">
    <div class="ds-hero__total">
      <span class="ds-hero__label" id="p-hero">Effort, ${rangeLabel}</span>
      <span class="ds-hero__value">${dur(counted)}</span>
      <span class="ds-split ds-hero__split" role="img" aria-label="${handPct}% hands-on, ${100 - handPct}% watching">${counted ? `<span class="hand" style="flex-grow:${hand}"></span><span class="ai" style="flex-grow:${ai}"></span>` : '<span class="none"></span>'}</span>
      <span class="ds-hero__key"><span><i class="dk-hand"></i>${handPct}% hands-on</span><span><i class="dk-ai"></i>${counted ? 100 - handPct : 0}% watching</span>${away ? `<span><i class="dk-away dk-hatched"></i>${dur(away)} unattended</span>` : ''}</span>
    </div>
    ${effortColumns(slice)}
    <dl class="ds-facts ds-facts--row">
      <div><dt>Active days</dt><dd class="ds-fact mono">${activeDays}<span class="of"> of ${slice.length}</span></dd></div>
      <div><dt>Prompts</dt><dd class="ds-fact mono">${sum((r) => r.prompts).toLocaleString('en-GB')}</dd></div>
      <div><dt>Commits</dt><dd class="ds-fact mono">${sum((r) => r.commits).toLocaleString('en-GB')}</dd></div>
      <div><dt>Average active day</dt><dd class="ds-fact mono">${dur(activeDays ? counted / activeDays : 0)}</dd></div>
    </dl>
  </section>
  <div class="ds-duo">
    <section class="ds-card ds-card--log" aria-labelledby="p-log"><div class="ds-card__head"><h2 id="p-log" class="ds-card__title">Recent work</h2></div>${workLog(p.log, m.end)}</section>
    <section class="ds-card" aria-labelledby="p-steer"><div class="ds-card__head"><h2 id="p-steer" class="ds-card__title ds-card__title--sm">How you steer it</h2></div>
      <div class="ds-lead" title="Prompts after the first, per agent session"><span class="ds-lead__value">${reprompts === null ? '–' : reprompts.toFixed(1)}</span><span class="ds-lead__label">reprompts per session</span></div>
      <dl class="ds-kv">
        <div title="AI-written lines still there a week later"><dt>AI code kept</dt><dd class="mono">${kept === null ? '–' : `${kept}%`}</dd></div>
        <div title="Times you sent a file back to the agent"><dt>Rework rounds</dt><dd class="mono">${sum((r) => r.rework_rounds)}</dd></div>
        <div title="Check-ins answered for Byte"><dt>Check-ins</dt><dd class="mono">${sum((r) => r.checkins)}</dd></div>
      </dl>
      <div class="ds-authors"><div class="ds-authors__head"><h3>Who wrote the code</h3><span class="mono">${ownPct === null ? '–' : `${ownPct}% yours`}</span></div>
        ${own + agent > 0 ? `<span class="ds-split ds-authors__split" role="img" aria-label="${lines(own)} typed by you, ${lines(agent)} by the agent or pasted">${own ? `<span class="hand" style="flex-grow:${own}"></span>` : ''}${agent ? `<span class="ai" style="flex-grow:${agent}"></span>` : ''}</span>
        <dl class="ds-authors__key"><div><dt><i class="dk-hand"></i>Typed by you</dt><dd class="mono">${lines(own)}</dd></div><div><dt><i class="dk-ai"></i>Agent or pasted</dt><dd class="mono">${lines(agent)}</dd></div></dl>` : '<p class="ds-sub">No commits yet.</p>'}
      </div>
    </section>
  </div>
  <div class="ds-trio">
    <section class="ds-card" aria-labelledby="p-lang"><div class="ds-card__head"><h2 id="p-lang" class="ds-card__title ds-card__title--sm">Languages</h2></div>${ranks(withOther(sumMaps(slice.map((r) => r.languages)), counted), counted)}</section>
    <section class="ds-card" aria-labelledby="p-tools"><div class="ds-card__head"><h2 id="p-tools" class="ds-card__title ds-card__title--sm">Tools</h2></div>${ranks(sumMaps(slice.map((r) => r.tools)).slice(0, 6), counted)}</section>
    <section class="ds-card" aria-labelledby="p-tok"><div class="ds-card__head"><h2 id="p-tok" class="ds-card__title ds-card__title--sm">Tokens and cost</h2></div>
      ${tokens === 0 ? '<p class="ds-sub">No agent tokens in this range.</p>' : `<div class="ds-lead"><span class="ds-lead__value">${dollars(cost)}</span><span class="ds-lead__label">at API prices, ${compactNumber(tokens)} tokens</span></div><dl class="ds-kv"><div><dt>Per active day</dt><dd class="mono">${dollars(activeDays ? cost / activeDays : 0)}</dd></div></dl>`}
    </section>
  </div>
  <section class="ds-card" aria-labelledby="p-cal"><div class="ds-card__head"><h2 id="p-cal" class="ds-card__title">Every day on ${esc(name)}</h2></div>${calendar(p.rows, span ? slice[0]?.date : null)}</section>`;
}

// What happened in one project, newest first: the app's ProjectLog. The days scroll freely in a
// window as tall as the card; the pills jump to the start of the day they name. Seven days are
// drawn at a time, and more join as the scroll nears the end.
const LOG_STEP = 7;
const CHEVRON = (dir) => `<svg class="chev chev-${dir}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${dir === 'up' ? 'M4 10l4-4 4 4' : 'M4 6l4 4 4-4'}"/></svg>`;

const logDayLabel = (s, end) => (s === end ? 'Today' : s === addDays(end, -1) ? 'Yesterday' : shortDay(s));

function logEntry(e) {
  if (e.kind === 'session' && e.counted) return `<span class="main"><b class="mono">${dur(e.seconds)}</b> session</span><span class="sub mono">${e.at}–${e.end}${e.prompts ? ` · ${plural(e.prompts, 'prompt')}` : ''}</span>`;
  if (e.kind === 'session') return `<span class="main quiet">Agent ran alone for ${dur(e.seconds)}</span><span class="sub">Not counted: nobody was there</span>`;
  if (e.kind === 'commit') return `<span class="main">Commit <code class="mono">${esc(e.commit || 'without a hash')}</code>${e.by_agent ? '<span class="tag">agent</span>' : ''}</span>${e.lines_added != null || e.lines_removed != null ? `<span class="sub mono"><span class="plus">+${e.lines_added ?? 0}</span> <span>−${e.lines_removed ?? 0}</span></span>` : ''}`;
  if (e.kind === 'snapshot') return `<span class="main">Snapshot on <b>${esc(e.branch || 'a detached head')}</b></span><span class="sub mono">${plural(e.files_changed ?? 0, 'file')} changed${e.commit ? ` · ${esc(e.commit)}` : ''}</span>`;
  if (e.text) return `<span class="main note">${esc(e.text)}</span><span class="sub">${e.kind === 'note' ? 'Note' : 'Check-in'}</span>`;
  return `<span class="main">${e.kind === 'note' ? 'Wrote a note' : 'Answered a check-in'}</span>`;
}

function logDay(day, end) {
  return `<li class="day"><h3 class="day-head"><span>${logDayLabel(day.date, end)}</span><span class="mono day-total">${day.seconds ? dur(day.seconds) : 'nothing counted'}</span></h3><ol class="entries">${[...day.entries].reverse().map((e) => `<li class="entry"><span class="at mono">${e.at}</span><span class="glyph g-${e.kind}${e.kind === 'session' && !e.counted ? ' g-away' : ''}" aria-hidden="true"></span><span class="body">${logEntry(e)}</span></li>`).join('')}</ol></li>`;
}

function workLog(log, end) {
  if (!log.length) return '<p class="ds-sub">Sessions, commits and check-ins show up here as you work on it.</p>';
  state.log = { log, end };
  return `<div class="ds-log" data-log>
    <div class="ds-log__scroller" tabindex="0" role="region" aria-label="Recent work, newest day first"><ol class="ds-log__days">${log.slice(0, LOG_STEP).map((d) => logDay(d, end)).join('')}</ol></div>
    <div class="ds-log__top hidden" inert><button type="button" class="ds-jump" data-logjump="prev"></button></div>
    <div class="ds-log__fade hidden"><button type="button" class="ds-jump" data-logjump="next"></button></div>
  </div>`;
}

/** The scroll behaviour of a drawn log: which day is at the top, and where the pills go. */
function wireLog(box) {
  const { log, end } = state.log;
  const scroller = box.querySelector('.ds-log__scroller');
  const list = box.querySelector('.ds-log__days');
  const top = box.querySelector('.ds-log__top'), fade = box.querySelector('.ds-log__fade');
  const prevBtn = top.querySelector('button'), nextBtn = fade.querySelector('button');
  let shown = Math.min(LOG_STEP, log.length);
  let prev = null, next = null;

  const days = () => list.children;
  const more = (upTo) => {
    if (upTo <= shown) return;
    list.insertAdjacentHTML('beforeend', log.slice(shown, upTo).map((d) => logDay(d, end)).join(''));
    shown = upTo;
  };
  const label = (i, dir) => `${CHEVRON(dir)}${logDayLabel(log[i].date, end)}${log[i].seconds ? `<span class="mono jump-dur">${dur(log[i].seconds)}</span>` : ''}`;

  function measure() {
    const t = scroller.scrollTop;
    // A day whose heading is within a heading's height of the top counts as the current one.
    let idx = 0;
    const els = days();
    for (let k = 0; k < els.length; k++) {
      if (els[k].offsetTop <= t + 44) idx = k;
      else break;
    }
    const mid = !!els[idx] && t > els[idx].offsetTop + 4;
    const atTop = t <= 4;
    const bottom = t + scroller.clientHeight;
    if (shown < log.length && bottom > scroller.scrollHeight - 600) more(Math.min(log.length, shown + LOG_STEP));
    const atEnd = shown >= log.length && bottom >= scroller.scrollHeight - 4;
    const p = atTop ? null : mid ? idx : Math.max(0, idx - 1);
    const n = atEnd || idx + 1 >= log.length ? null : idx + 1;
    if (p !== prev) {
      prev = p;
      top.classList.toggle('hidden', p === null);
      top.inert = p === null;
      if (p !== null) { prevBtn.innerHTML = label(p, 'up'); prevBtn.setAttribute('aria-label', `Back to ${logDayLabel(log[p].date, end)}`); }
    }
    if (n !== next) {
      next = n;
      fade.classList.toggle('hidden', n === null);
      nextBtn.hidden = n === null;
      if (n !== null) { nextBtn.innerHTML = label(n, 'down'); nextBtn.setAttribute('aria-label', `On to ${logDayLabel(log[n].date, end)}`); }
    }
  }

  function go(target) {
    if (target === null) return;
    if (target >= shown) more(Math.min(log.length, target + LOG_STEP));
    const el = days()[target];
    if (!el) return;
    const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
    scroller.scrollTo({ top: el.offsetTop, behavior: reduce ? 'auto' : 'smooth' });
  }

  prevBtn.addEventListener('click', () => go(prev));
  nextBtn.addEventListener('click', () => go(next));
  scroller.addEventListener('scroll', measure, { passive: true });
  // The window's height follows the card, so measure again when it changes.
  new ResizeObserver(() => measure()).observe(scroller);
  requestAnimationFrame(measure);
}

function periodOf(unit, off, today) {
  if (unit === 'week') {
    const from = addDays(addDays(today, -((localDate(today).getDay() + 6) % 7)), off * 7);
    return { from, to: addDays(from, 6) };
  }
  const t = localDate(today);
  const first = new Date(t.getFullYear(), t.getMonth() + off, 1);
  return { from: isoOf(first), to: isoOf(new Date(first.getFullYear(), first.getMonth() + 1, 0)) };
}

function recapsView(m) {
  const unit = state.recapUnit, off = state.recapOffset;
  const period = periodOf(unit, off, m.end);
  const canBack = period.from > m.since, canForward = off < 0;
  const recs = recaps(m, period.from, period.to);
  const byDate = new Map(recs.map((r) => [r.date, r]));
  const effort = (r) => r.hand + r.ai;
  const total = recs.reduce((t, r) => t + effort(r), 0), hand = recs.reduce((t, r) => t + r.hand, 0);
  const active = recs.filter((r) => effort(r) > 0).length;
  const ceiling = Math.max(1, Math.ceil(Math.max(1, ...recs.map(effort)) / 3600)) * 3600;
  let delta = null;
  if (recs.length) {
    const prev = periodOf(unit, off - 1, m.end);
    const same = recaps(m, prev.from, addDays(prev.from, recs.length - 1));
    if (same.length >= recs.length) delta = total - same.reduce((t, r) => t + effort(r), 0);
  }
  const pm = new Map();
  for (const r of recs) for (const p of r.projects) pm.set(p.name, (pm.get(p.name) ?? 0) + p.seconds);
  const projects = [...pm].map(([name, seconds]) => ({ name, seconds })).sort((a, b) => b.seconds - a.seconds);
  const shown = projects.slice(0, 6), topP = Math.max(1, projects[0]?.seconds ?? 1);
  const short = (s, o) => fmt(s, o);
  const sameMonth = period.from.slice(0, 7) === period.to.slice(0, 7);
  const rangeLabel = unit === 'month' ? short(period.from, { month: 'long', year: 'numeric' }) : `${short(period.from, sameMonth ? { day: 'numeric' } : { day: 'numeric', month: 'short' })} – ${short(period.to, { day: 'numeric', month: 'short', year: 'numeric' })}`;
  const name = off === 0 ? `This ${unit}` : off === -1 ? `Last ${unit}` : unit === 'week' ? `Week of ${short(period.from, { day: 'numeric', month: 'short' })}` : short(period.from, { month: 'long' });
  const dates = [];
  for (let d = period.from; d <= period.to; d = addDays(d, 1)) dates.push(d);
  const colLabel = (s) => (unit === 'week' ? short(s, { weekday: 'short' }) : String(localDate(s).getDate()));
  const entries = [];
  for (const r of [...recs].reverse()) {
    const last = entries.at(-1);
    if (effort(r) > 0) entries.push({ kind: 'day', id: r.date, r });
    else if (last?.kind === 'quiet' && last.from === addDays(r.date, 1)) { last.from = r.date; last.n++; } else entries.push({ kind: 'quiet', id: r.date, from: r.date, to: r.date, n: 1 });
  }
  const quietLabel = (e) => (e.n === 1 ? short(e.from, { weekday: 'short', day: 'numeric', month: 'short' }) : `${short(e.from, { weekday: 'short', day: 'numeric' })} – ${short(e.to, { weekday: 'short', day: 'numeric', month: 'short' })}`);
  return `${head(rangeLabel, 'Recaps', `<div class="ds-stepper" role="group" aria-label="Period"><button type="button" aria-label="Previous ${unit}" data-step="-1"${canBack ? '' : ' disabled'}>${ICON.left}</button><span class="ds-stepper__name" aria-live="polite">${esc(name)}</span><button type="button" aria-label="Next ${unit}" data-step="1"${canForward ? '' : ' disabled'}>${ICON.right}</button></div>${segmented('Range', [{ id: 'week', label: 'Week' }, { id: 'month', label: 'Month' }], unit, 'data-unit')}`)}
  <div class="ds-duo ds-duo--recap">
    <section class="ds-card ds-effort" aria-labelledby="r-chart">
      <div class="ds-figures">
        <div class="lead"><h2 id="r-chart" class="ds-sub">Effort</h2><span class="ds-figure">${dur(total)}</span>${delta !== null && (delta !== 0 || total > 0) ? `<span class="ds-delta">${delta === 0 ? 'Same' : `${delta > 0 ? '+' : '−'}${dur(Math.abs(delta))}`} ${off === 0 ? `on this point last ${unit}` : `on the ${unit} before`}</span>` : ''}</div>
        <div><span class="ds-sub">Active days</span><span class="ds-figure ds-figure--sm">${active}<span class="of">&nbsp;of ${recs.length}</span></span></div>
        <div><span class="ds-sub">Per active day</span><span class="ds-figure ds-figure--sm">${dur(active ? total / active : 0)}</span></div>
        <div><span class="ds-sub">Hands-on</span><span class="ds-figure ds-figure--sm">${total ? Math.round((hand / total) * 100) : 0}%</span></div>
      </div>
      <div class="ds-rchart${unit === 'month' ? ' month' : ''}"><span class="ds-rchart__ceil mono" aria-hidden="true">${dur(ceiling)}</span>
        <div class="ds-rchart__cols">${dates.map((d) => {
          const r = byDate.get(d);
          if (!r) return `<span class="col none" aria-hidden="true"><span class="stack"></span><span class="day mono">${colLabel(d)}</span></span>`;
          const s = effort(r);
          return `<button type="button" class="col" data-jump="${d}" aria-label="${shortDay(d)}: ${dur(s)}. Show the day." title="${shortDay(d)}: ${dur(s)} (${dur(r.hand)} hands-on, ${dur(r.ai)} watching)"><span class="stack" style="height:${(s / ceiling) * 100}%">${r.ai ? `<span class="ai" style="flex-grow:${r.ai}"></span>` : ''}${r.hand ? `<span class="hand" style="flex-grow:${r.hand}"></span>` : ''}</span><span class="day mono${d === m.end ? ' today' : ''}">${colLabel(d)}</span></button>`;
        }).join('')}</div>
      </div>
      <div class="ds-key" aria-hidden="true"><i class="dk-hand"></i>Hands-on <i class="dk-ai"></i>Watching</div>
    </section>
    <section class="ds-card" aria-labelledby="r-where"><h2 id="r-where" class="ds-card__title ds-card__title--sm">Where the time went</h2>
      ${projects.length === 0 ? `<p class="ds-sub">Nothing counted in this ${unit}.</p>` : `<ul class="ds-rproj">${shown.map((p) => `<li><span class="pname">${projectLink(p.name)}<span class="mono">${dur(p.seconds)}</span></span><span class="pbar" aria-hidden="true"><span style="width:${(p.seconds / topP) * 100}%"></span></span></li>`).join('')}</ul>${projects.length > shown.length ? `<p class="ds-sub">${projects.length - shown.length} more, ${dur(projects.slice(shown.length).reduce((t, p) => t + p.seconds, 0))}</p>` : ''}`}
    </section>
  </div>
  <section class="ds-card" aria-labelledby="r-days"><div class="ds-card__head"><h2 id="r-days" class="ds-card__title">Day by day</h2></div>
    ${entries.length === 0 ? `<p class="ds-sub">Nothing tracked yet in this ${unit}.</p>` : `<ol class="ds-rdays">${entries.map((e) => e.kind === 'day' ? `<li id="rday-${e.id}" class="entry">
        <span class="when"><span class="dnum">${localDate(e.r.date).getDate()}</span><span class="wd">${e.r.date === m.end ? 'Today' : short(e.r.date, { weekday: 'short' })}</span></span>
        <div class="body"><p class="summary">${esc(e.r.summary)}</p>
          ${e.r.projects.length ? `<ul class="chips" aria-label="Projects">${e.r.projects.slice(0, 4).map((p) => `<li>${p.name === 'No project' ? `<span class="chip none">${esc(p.name)} <span class="mono">${dur(p.seconds)}</span></span>` : `<button type="button" class="chip" data-project="${esc(p.name)}">${esc(p.name)} <span class="mono">${dur(p.seconds)}</span></button>`}</li>`).join('')}${e.r.projects.length > 4 ? `<li class="chip-more">+${e.r.projects.length - 4}</li>` : ''}</ul>` : ''}
          <span class="meta">${dur(e.r.hand)} hands-on · ${dur(e.r.ai)} watching${e.r.checkins ? ` · ${plural(e.r.checkins, 'check-in')}` : ''}${e.r.away ? ` · ${dur(e.r.away)} unattended` : ''}</span></div>
        <span class="sum"><span class="mono">${dur(effort(e.r))}</span><span class="ds-split" aria-hidden="true"><span class="hand" style="flex-grow:${e.r.hand}"></span><span class="ai" style="flex-grow:${e.r.ai}"></span></span></span>
      </li>` : `<li id="rday-${e.id}" class="quiet" data-from="${e.from}" data-to="${e.to}"><span>${quietLabel(e)}</span><span class="rule" aria-hidden="true"></span><span>${e.n === 1 ? 'Nothing tracked' : `${e.n} days, nothing tracked`}</span></li>`).join('')}</ol>`}
  </section>`;
}

const pictureUrl = (p, file) => `/api/v1/snapshots/${p}/${file}`;
const snapRef = (s) => (s.commit ? `${s.branch || 'detached'} · ${s.commit}` : `Session ${s.window}`);
const snapFiles = (n) => (n === 0 ? 'Clean' : plural(n, 'file') + ' changed');

/** A snapshot's picture in its frame; the commit (or the time) stands in when it has none. */
function snapFrame(s, size = 'sm') {
  const cls = `ds-frame${size === 'lg' ? ' ds-frame--lg' : ''}${s.picture ? ' has-pic' : ''}`;
  if (!s.picture) return `<span class="${cls}" aria-hidden="true"><span class="mono">${esc(s.commit || s.at)}</span></span>`;
  const alt = `Your screen on ${formatDay(s.date)} at ${s.at}, ${s.project}`;
  return `<span class="${cls}"><img src="${pictureUrl(s.picture, size === 'sm' ? 'thumb.jpg' : 'full.jpg')}" alt="${esc(alt)}"${size === 'sm' ? ' loading="lazy"' : ''} decoding="async" draggable="false"></span>`;
}

function snapshotsView(m) {
  const all = snapshots(m);
  const weekFrom = addDays(m.end, -((localDate(m.end).getDay() + 6) % 7));
  const thisWeek = all.filter((s) => s.date >= weekFrom).length;
  const projects = [...all.reduce((map, s) => map.set(s.project, [...(map.get(s.project) ?? []), s]), new Map())].map(([name, items]) => ({ name, items }));
  const active = state.snapProject;
  const list = active ? all.filter((s) => s.project === active) : all;
  state.snapOrder = list;
  const actions = projects.length > 1 && !active ? segmented('Show snapshots by', [{ id: 'day', label: 'Days' }, { id: 'project', label: 'Projects' }], state.snapView, 'data-snapview') : '';
  let body;
  if (!all.length) {
    body = `<section class="ds-snap-empty"><img src="img/byte-nerd.png" alt="" width="96" height="92"><h2 class="ds-card__title">Catch it while it works</h2><p>A snapshot keeps the branch and commit you were on, with a picture of your screen. Take one from the app and it shows up here. Only you can see the pictures.</p></section>`;
  } else {
    const chips = projects.length > 1 ? `<div class="ds-chips" role="group" aria-label="Project"><button class="chip" type="button" data-snapproject="" aria-pressed="${!active}">All projects<span class="mono">${all.length}</span></button>${projects.map((p) => `<button class="chip" type="button" data-snapproject="${esc(p.name)}" aria-pressed="${active === p.name}">${esc(p.name)}<span class="mono">${p.items.length}</span></button>`).join('')}</div>` : '';
    if (state.snapView === 'project' && !active) {
      body = `${chips}<ul class="ds-shots">${projects.map((p) => {
        const cover = p.items.find((s) => s.picture) ?? p.items[0];
        return `<li><button type="button" class="ds-shot" data-snapproject="${esc(p.name)}"><span class="ds-stackframe" data-depth="${Math.min(p.items.length, 3)}">${snapFrame(cover)}</span><span class="meta"><span class="top"><b>${esc(p.name)}</b><span class="mono">${p.items.length}</span></span><span class="ref mono">Last ${shortDay(p.items[0].date)} · ${p.items[0].at}</span></span></button></li>`;
      }).join('')}</ul>`;
    } else {
      const [latest, ...rest] = list;
      const byDay = new Map();
      for (const s of rest) byDay.set(s.date, [...(byDay.get(s.date) ?? []), s]);
      const title = (s) => (active ? (s.branch || 'detached') : s.project);
      const sub = (s) => (active ? (s.commit ? `${s.commit} · ${snapFiles(s.files)}` : `Session ${s.window}`) : snapRef(s));
      body = `${chips}<section class="ds-card ds-latest" aria-labelledby="s-latest"><button type="button" class="ds-latest__open" data-shot="${latest.ts}" aria-label="Open the latest snapshot">${snapFrame(latest, 'lg')}</button>
        <div class="facts"><div><span class="when mono">${formatDay(latest.date)} · ${latest.at}</span><h2 id="s-latest" class="ds-card__title">${esc(latest.project)}</h2></div>
          <dl class="ds-kv"><div><dt>Branch</dt><dd class="mono">${esc(latest.branch || (latest.commit ? 'detached' : '–'))}</dd></div><div><dt>Commit</dt><dd class="mono">${esc(latest.commit || '–')}</dd></div><div><dt>Working tree</dt><dd>${latest.commit ? snapFiles(latest.files) : '–'}</dd></div><div><dt>Session</dt><dd class="mono">${latest.window}</dd></div></dl>
          ${latest.picture ? '' : '<p class="ds-sub">No picture of this one yet. The app uploads it within a minute of taking it.</p>'}</div></section>
        ${[...byDay].map(([date, items]) => `<section class="ds-snapday" aria-labelledby="sd-${date}"><h2 id="sd-${date}" class="ds-snapday__title">${formatDay(date)}<span class="mono">${items.length}</span></h2><ul class="ds-shots">${items.map((s) => `<li><button type="button" class="ds-shot" data-shot="${s.ts}">${snapFrame(s)}<span class="meta"><span class="top"><b>${esc(title(s))}</b><span class="mono">${s.at}</span></span><span class="ref mono">${esc(sub(s))}</span></span></button></li>`).join('')}</ul></section>`).join('')}`;
    }
  }
  return `${head(`${thisWeek} this week${projects.length > 1 && !active ? `&ensp;·&ensp;${plural(projects.length, 'project')}` : ''}`, 'Snapshots', actions)}${body}`;
}

// ---- the picture viewer ----

let viewer = null;

function viewerEl() {
  if (viewer) return viewer;
  viewer = document.createElement('dialog');
  viewer.className = 'ds-viewer';
  viewer.setAttribute('aria-labelledby', 'ds-viewer-title');
  viewer.addEventListener('click', (e) => { if (e.target === viewer) viewer.close(); });
  viewer.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); stepViewer(e.key === 'ArrowLeft' ? -1 : 1); }
  });
  viewer.addEventListener('close', () => { state.viewing = null; });
  shell.append(viewer);
  return viewer;
}

function paintViewer() {
  const order = state.snapOrder ?? [];
  const at = order.findIndex((s) => s.ts === state.viewing);
  if (at < 0) { viewer?.close(); return; }
  const s = order[at];
  const arrow = (d, label, path) => (order.length > 1 ? `<button class="ds-v-icon ds-v-step" type="button" data-vstep="${d}" aria-label="${label}"><svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${path}"/></svg></button>` : '');
  const v = viewerEl();
  v.innerHTML = `<header class="ds-v-bar"><div class="ds-v-title"><h2 id="ds-viewer-title">${esc(s.project)}</h2><span class="mono">${formatDay(s.date)} · ${s.at}</span></div>
      <div class="ds-v-actions"><span class="mono ds-v-count">${at + 1} / ${order.length}</span><button class="ds-v-icon" type="button" data-vclose aria-label="Close"><svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M5 5l10 10M15 5 5 15"/></svg></button></div></header>
    <div class="ds-v-stage">${arrow(-1, 'Previous snapshot', 'M12 4.5 6.5 10l5.5 5.5')}<div class="ds-v-picture">${s.picture ? `<img src="${pictureUrl(s.picture, 'full.jpg')}" alt="Your screen on ${esc(formatDay(s.date))} at ${s.at}, ${esc(s.project)}" decoding="async" draggable="false">` : snapFrame(s, 'lg')}</div>${arrow(1, 'Next snapshot', 'M8 4.5 13.5 10 8 15.5')}</div>
    <footer class="ds-v-foot mono"><span>${esc(snapRef(s))}</span>${s.commit ? `<span>${snapFiles(s.files)}</span>` : ''}<span>Session ${s.window}</span></footer>`;
  v.querySelector('[data-vclose]').addEventListener('click', () => v.close());
  v.querySelectorAll('[data-vstep]').forEach((b) => b.addEventListener('click', () => stepViewer(Number(b.dataset.vstep))));
}

function openViewer(ts) {
  state.viewing = ts;
  paintViewer();
  const v = viewerEl();
  if (!v.open) v.showModal();
}

function stepViewer(d) {
  const order = state.snapOrder ?? [];
  const at = order.findIndex((s) => s.ts === state.viewing);
  if (at < 0 || !order.length) return;
  state.viewing = order[(at + d + order.length) % order.length].ts;
  paintViewer();
  viewer.querySelector(`[data-vstep="${d}"]`)?.focus();
}

function settingsView() {
  const me = state.me;
  return `${head('Your account', 'Settings')}
  <div class="ds-duo ds-duo--even">
    <section class="ds-card" aria-labelledby="st-acct"><div class="ds-card__head"><h2 id="st-acct" class="ds-card__title ds-card__title--sm">Hack Club account</h2></div>
      <div class="ds-account"><span class="ds-avatar ds-avatar--lg" data-avatar aria-hidden="true"></span><span><b>${esc(shownName())}</b><span class="ds-sub">@${esc(me.username)}</span></span></div>
      <dl class="ds-kv"><div><dt>Username</dt><dd class="mono">${esc(me.username)}</dd></div><div><dt>Slack</dt><dd class="mono">${esc(me.slack_id ?? '–')}</dd></div></dl>
      <button type="button" class="btn btn--secondary" data-sign-out>Sign out</button>
    </section>
    <section class="ds-card" aria-labelledby="st-app"><div class="ds-card__head"><h2 id="st-app" class="ds-card__title ds-card__title--sm">The app</h2></div>
      <p class="ds-sub ds-sub--body">The app does the tracking, and its settings (your plan’s price, day notes, the attention window) live there. Every computer you sign in on with this account adds up here.</p>
      <a class="btn btn--primary" href="https://github.com/MIXIDtheSilly/Hindsight/releases">Download the beta</a>
    </section>
  </div>`;
}

const TABS = { home: 'Home', today: 'Today', projects: 'Projects', recaps: 'Recaps', snapshots: 'Snapshots', settings: 'Settings', project: 'Projects' };

// ---- drawing and wiring -----------------------------------------------------------------------

const viewEl = () => shell.querySelector('[data-view]');

function render({ keepScroll = false } = {}) {
  const el = viewEl();
  const m = state.model;
  if (state.error) { el.innerHTML = `<p class="ds-status">${esc(state.error)}</p>`; return; }
  if (!m) { el.innerHTML = '<p class="ds-status">Loading your hours…</p>'; return; }
  const empty = !m.days.some((d) => d.hand + d.ai + d.away > 0);
  if (empty && state.tab !== 'settings') {
    el.innerHTML = `${head(formatDay(m.end), `${greeting()}, ${firstName()}`)}<section class="ds-start"><div><h2>Nothing counted yet</h2><p>Install the app and sign in there with this same Hack Club account. Your hours show up here a few minutes after you start working.</p><div class="btn-row"><a class="btn btn--primary" href="https://github.com/MIXIDtheSilly/Hindsight/releases">Download the beta</a></div></div><img src="img/byte-wave.png" alt="" width="180" height="172"></section>`;
  } else {
    el.innerHTML = {
      home: () => homeView(m), today: () => todayView(m), projects: () => projectsView(m), project: () => projectView(m),
      recaps: () => recapsView(m), snapshots: () => snapshotsView(m), settings: () => settingsView(),
    }[state.tab]();
  }
  shell.querySelectorAll('[data-tab]').forEach((b) => {
    const on = b.dataset.tab === state.tab || (b.dataset.tab === 'projects' && state.tab === 'project');
    on ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current');
  });
  document.title = `${state.tab === 'project' ? state.project : TABS[state.tab]} · Hindsight`;
  wire(el);
  paintProfile();
  if (state.tab !== 'snapshots') viewer?.close();
  else if (viewer?.open) paintViewer();
  if (!keepScroll) scrollTo({ top: 0 });
}

function go(tab, extra = {}, push = true) {
  Object.assign(state, { tab }, extra);
  if (push) history.pushState({ hs: true, tab, project: state.project }, '', location.pathname + location.search);
  render();
}

function wire(el) {
  // the hover layers
  el.querySelectorAll('[data-hover-list]').forEach((list) => list.querySelectorAll('li').forEach((li) => {
    li.addEventListener('pointerenter', () => { list.classList.add('has-focus'); li.classList.add('on'); });
    li.addEventListener('pointerleave', () => { list.classList.remove('has-focus'); li.classList.remove('on'); });
  }));
  el.querySelectorAll('[data-donut]').forEach((box) => {
    const value = box.querySelector('.ds-donut__value'), what = box.querySelector('.ds-donut__what');
    const legend = [...box.querySelectorAll('.ds-legend li')];
    const focus = (k) => {
      const li = legend.find((x) => x.dataset.k === k);
      value.textContent = dur(li ? Number(li.dataset.v) : Number(box.dataset.total));
      what.textContent = li ? li.dataset.label : 'effort';
      box.querySelectorAll('.seg').forEach((c) => { c.classList.toggle('on', c.dataset.k === k); c.classList.toggle('dim', !!k && c.dataset.k !== k); });
      legend.forEach((x) => x.classList.toggle('on', x.dataset.k === k));
    };
    box.querySelectorAll('[data-k]').forEach((n) => { n.addEventListener('pointerenter', () => focus(n.dataset.k)); n.addEventListener('pointerleave', () => focus(null)); });
  });
  el.querySelectorAll('[data-cal]').forEach((box) => {
    const readout = box.querySelector('.ds-cal__readout');
    box.querySelectorAll('.ds-day[data-d]').forEach((n) => {
      n.addEventListener('pointerenter', () => { n.classList.add('on'); const s = Number(n.dataset.s); readout.innerHTML = `<b>${shortDay(n.dataset.d)}</b> · ${s ? `${dur(s)} counted` : 'Nothing counted'}`; });
      n.addEventListener('pointerleave', () => { n.classList.remove('on'); readout.innerHTML = box.dataset.idle; });
    });
    const scroll = box.querySelector('.ds-cal__scroll');
    scroll.scrollLeft = scroll.scrollWidth;
  });
  el.querySelectorAll('[data-ecols]').forEach((box) => {
    const read = box.querySelector('.ds-ecols__read'), cols = box.querySelector('.ds-ecols__cols');
    box.querySelectorAll('.ds-ecol').forEach((c) => {
      c.addEventListener('pointerenter', () => { cols.classList.add('has-focus'); c.classList.add('on'); read.innerHTML = c.dataset.read; });
      c.addEventListener('pointerleave', () => { cols.classList.remove('has-focus'); c.classList.remove('on'); read.innerHTML = box.dataset.idle; });
    });
  });
  el.querySelectorAll('[data-tl]').forEach((box) => {
    const pair = (i, on) => box.querySelectorAll(`[data-i="${i}"]`).forEach((n) => n.classList.toggle('is-active', on));
    box.querySelectorAll('[data-i]').forEach((n) => { n.addEventListener('pointerenter', () => pair(n.dataset.i, true)); n.addEventListener('pointerleave', () => pair(n.dataset.i, false)); });
  });

  // controls
  el.querySelectorAll('[data-home-range]').forEach((b) => b.addEventListener('click', () => { state.homeRange = b.dataset.homeRange; render({ keepScroll: true }); }));
  el.querySelectorAll('[data-project-range]').forEach((b) => b.addEventListener('click', () => { state.projectRange = b.dataset.projectRange; render({ keepScroll: true }); }));
  el.querySelectorAll('[data-project]').forEach((b) => b.addEventListener('click', () => go('project', { project: b.dataset.project, projectRange: '30d' })));
  el.querySelectorAll('[data-go]').forEach((b) => b.addEventListener('click', () => go(b.dataset.go)));
  el.querySelectorAll('[data-sort]').forEach((b) => b.addEventListener('click', () => { state.sort = b.dataset.sort; store.set('projects.sort', state.sort); render({ keepScroll: true }); }));
  el.querySelectorAll('[data-unit]').forEach((b) => b.addEventListener('click', () => { if (state.recapUnit !== b.dataset.unit) { state.recapUnit = b.dataset.unit; state.recapOffset = 0; render({ keepScroll: true }); } }));
  el.querySelectorAll('[data-step]').forEach((b) => b.addEventListener('click', () => { state.recapOffset += Number(b.dataset.step); render({ keepScroll: true }); }));
  el.querySelectorAll('[data-jump]').forEach((b) => b.addEventListener('click', () => {
    const date = b.dataset.jump;
    const target = el.querySelector(`#rday-${date}`) ?? [...el.querySelectorAll('.ds-rdays .quiet')].find((q) => date >= q.dataset.from && date <= q.dataset.to);
    if (!target) return;
    target.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth', block: 'center' });
    target.classList.add('flash');
    setTimeout(() => target.classList.remove('flash'), 1600);
  }));
  el.querySelectorAll('[data-snapview]').forEach((b) => b.addEventListener('click', () => { state.snapView = b.dataset.snapview; render({ keepScroll: true }); }));
  el.querySelectorAll('[data-snapproject]').forEach((b) => b.addEventListener('click', () => { state.snapProject = b.dataset.snapproject || null; if (state.snapProject) state.snapView = 'day'; render({ keepScroll: true }); }));
  el.querySelectorAll('[data-log]').forEach(wireLog);
  el.querySelectorAll('[data-shot]').forEach((b) => b.addEventListener('click', () => openViewer(Number(b.dataset.shot))));
  el.querySelectorAll('[data-sign-out]').forEach((b) => b.addEventListener('click', () => signOut(b)));

  const search = el.querySelector('#ds-search');
  if (search) {
    const list = el.querySelector('[data-plist]');
    const all = projectList(state.model);
    const redraw = () => {
      list.innerHTML = projectRows(state.model, all);
      list.querySelectorAll('[data-project]').forEach((b) => b.addEventListener('click', () => go('project', { project: b.dataset.project, projectRange: '30d' })));
      list.querySelector('[data-clear-search]')?.addEventListener('click', () => { search.value = ''; state.query = ''; redraw(); search.focus(); });
      const n = list.querySelectorAll('.ds-prow:not(.ds-prow--head)').length;
      el.querySelector('[data-match-status]').textContent = state.query ? `${n} of ${all.length} projects match` : '';
    };
    search.addEventListener('input', () => { state.query = search.value; redraw(); });
    search.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && search.value) { e.preventDefault(); search.value = ''; state.query = ''; redraw(); }
      else if (e.key === 'Enter') { const first = list.querySelector('[data-project]'); if (first) { e.preventDefault(); first.click(); } }
    });
  }
}

// "/" jumps to the project search; left and right step through recaps.
addEventListener('keydown', (e) => {
  if (!root.classList.contains('is-dash') || e.ctrlKey || e.metaKey || e.altKey) return;
  const t = e.target;
  if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return;
  if (e.key === '/' && state.tab === 'projects') { const s = document.getElementById('ds-search'); if (s) { e.preventDefault(); s.focus(); s.select(); } }
  if (state.tab === 'recaps' && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) viewEl().querySelector(`[data-step="${e.key === 'ArrowLeft' ? -1 : 1}"]:not([disabled])`)?.click();
});

addEventListener('popstate', (e) => {
  if (!root.classList.contains('is-dash') || !e.state?.hs) return;
  go(e.state.tab, { project: e.state.project ?? null }, false);
});

// ---- sign-in state ------------------------------------------------------------------------------

async function fetchJson(url) {
  const res = await fetch(url, { credentials: 'same-origin', headers: { Accept: 'application/json' } });
  if (!res.ok) { const err = new Error(`${url}: ${res.status}`); err.status = res.status; throw err; }
  return res.json();
}

function rangeQuery(days) {
  const end = localDate(addDays(todayIso(), 1)).getTime();
  const start = localDate(addDays(todayIso(), 1 - days)).getTime();
  const tz = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  return `start=${start}&end=${end}&tz=${encodeURIComponent(tz)}`;
}

async function signOut(button) {
  if (button) button.disabled = true;
  try { await fetch('/auth/logout', { method: 'POST', credentials: 'same-origin' }); } catch { /* offline: the cookie stays, try again later */ }
  store.set(SIGNED_IN_HINT, null);
  location.href = '/';
}

/** The name and picture in the sidebar and on Settings: Slack's, as in the app, else your
 *  username and its initial. */
function paintProfile() {
  if (!state.me) return;
  const name = shownName();
  const user = `@${state.me.username}`;
  shell.querySelectorAll('[data-account-name]').forEach((n) => { n.textContent = name; });
  shell.querySelectorAll('[data-account-user]').forEach((n) => { n.textContent = name === state.me.username ? '' : user; n.hidden = name === state.me.username; });
  const picture = state.slack?.image_url;
  const initial = name.trim().charAt(0).toUpperCase() || '?';
  shell.querySelectorAll('[data-avatar]').forEach((n) => {
    if (picture && n.dataset.src !== picture) {
      const img = new Image();
      img.alt = '';
      img.width = img.height = 52;
      img.referrerPolicy = 'no-referrer';
      img.decoding = 'async';
      img.addEventListener('error', () => { n.textContent = initial; n.dataset.src = ''; });
      img.src = picture;
      n.replaceChildren(img);
      n.dataset.src = picture;
    } else if (!picture) {
      n.textContent = initial;
      n.dataset.src = '';
    }
  });
}

/** Slack's answer, kept from the last visit so the name doesn't change under you. */
function cachedSlack(username) {
  try {
    const c = JSON.parse(store.get(SLACK_HINT) ?? 'null');
    return c?.u === username ? c.p : null;
  } catch { return null; }
}

async function loadSlack() {
  try {
    const p = await fetchJson('/api/v1/me/slack');
    state.slack = p;
    store.set(SLACK_HINT, JSON.stringify({ u: state.me.username, p }));
    paintProfile();
    if (state.model && (state.tab === 'home' || state.tab === 'settings')) render({ keepScroll: true });
  } catch { /* the username stays */ }
}

async function loadPictures() {
  try {
    const r = await fetchJson('/api/v1/snapshots');
    state.pictures = Array.isArray(r.pictures) ? r.pictures : [];
    if (state.model && state.tab === 'snapshots') render({ keepScroll: true });
  } catch { /* the snapshots show without pictures */ }
}

async function start() {
  if (!shell) return;
  shell.querySelectorAll('[data-tab]').forEach((b) => b.addEventListener('click', () => go(b.dataset.tab)));

  let me = null;
  try { me = await fetchJson('/api/v1/me'); } catch { me = null; }
  store.set(SIGNED_IN_HINT, me ? '1' : null);
  root.classList.toggle('is-signed-in', !!me);
  if (!me) { root.classList.remove('is-dash'); return; }

  state.me = me;
  state.slack = cachedSlack(me.username);
  paintProfile();
  root.classList.add('is-dash');
  history.replaceState({ hs: true, tab: 'home', project: null }, '', location.pathname + location.search);
  render();
  loadSlack();
  loadPictures();

  // The official numbers for a year, with the last five weeks of detail first so Home and
  // Today draw quickly; the rest of the detail follows.
  let historyData;
  try {
    const [h, recent] = await Promise.all([
      fetchJson(`/api/v1/history?${rangeQuery(371)}`),
      fetchJson(`/api/v1/rollups?${rangeQuery(35)}`).catch(() => null),
    ]);
    historyData = h;
    state.model = buildModel(h, recent);
  } catch {
    state.error = 'The server didn’t answer just now. Reload in a minute to see your hours.';
  }
  render({ keepScroll: true });
  if (!historyData) return;
  try {
    const year = await fetchJson(`/api/v1/rollups?${rangeQuery(371)}`);
    state.model = buildModel(historyData, year);
    render({ keepScroll: true });
  } catch { /* the five weeks stay */ }
}

start();
