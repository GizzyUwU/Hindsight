<script lang="ts">
  import { formatDuration, formatShortDay, isoDay, localDate } from '$lib/api';
  import { live } from '$lib/live.svelte';
  import * as mock from '$lib/mock';
  import ActivityCalendar from '$lib/components/ActivityCalendar.svelte';
  import ProjectBars from '$lib/components/ProjectBars.svelte';
  import TimeDonut from '$lib/components/TimeDonut.svelte';

  // Everything at once. History isn't served by the daemon yet, so this page is sample data in the app.
  const sample = $derived(live.inApp);
  const end = $derived(live.inApp ? isoDay(new Date()) : mock.today.date);

  let range = $state<mock.Range>('7d');
  const o = $derived(mock.overview(range, end));
  const history = $derived(mock.activity(end));
  const streak = $derived(mock.streaks(history));

  const handPct = $derived(o.counted ? Math.round((o.hand / o.counted) * 100) : 0);
  const from = $derived(range === 'all' ? null : (o.days[0]?.date ?? null));
  const period = $derived(
    range === 'all'
      ? `Since ${localDate(mock.trackingSince).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}`
      : `${formatShortDay(o.days[0].date)} to today`
  );

  const top = <T extends { seconds: number }>(xs: T[]) => xs.reduce((a, b) => (b.seconds > a.seconds ? b : a));
  const topProject = $derived(
    o.projects
      .map((p) => ({ name: p.name, seconds: p.hand + p.ai }))
      .reduce((a, b) => (b.seconds > a.seconds ? b : a))
  );
  const topLanguage = $derived(top(o.languages));
  const topTool = $derived(top(o.tools));

  const busiestWeekday = $derived.by(() => {
    const sums = Array(7).fill(0);
    const counts = Array(7).fill(0);
    for (const d of history) {
      const w = localDate(d.date).getDay();
      sums[w] += d.hand + d.ai;
      counts[w] += 1;
    }
    const best = sums.map((s, i) => s / Math.max(1, counts[i])).reduce((b, v, i, a) => (v > a[b] ? i : b), 0);
    return {
      name: new Date(2026, 10, 15 + best).toLocaleDateString('en-GB', { weekday: 'long' }),
      seconds: sums[best] / Math.max(1, counts[best])
    };
  });

  const name = $derived(live.inApp ? (live.slack?.display_name ?? live.status?.username ?? null) : 'orpheus');
  const greeting = $derived.by(() => {
    const h = new Date().getHours();
    return h < 5 ? 'Up late' : h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening';
  });

  const share = (s: number) => (o.counted ? Math.round((s / o.counted) * 100) : 0);
</script>

<svelte:head><title>Home · Hindsight</title></svelte:head>

<header class="page-head">
  <div>
    <span class="eyebrow">{period}</span>
    <h1 class="page-title">{greeting}{name ? `, ${name}` : ''}</h1>
  </div>
  <div class="page-actions">
    <div class="segmented" role="group" aria-label="Date range">
      {#each mock.ranges as r (r.id)}
        <button type="button" aria-pressed={range === r.id} onclick={() => (range = r.id)}>{r.label}</button>
      {/each}
    </div>
  </div>
</header>

<section class="hero" aria-labelledby="hero-title">
  <div class="total">
    <span class="hero-label" id="hero-title">
      Counted, {mock.ranges.find((r) => r.id === range)?.label.toLowerCase()}
      {#if sample}<span class="sample sample--field">Sample</span>{/if}
    </span>
    <span class="hero-value">{formatDuration(o.counted)}</span>
    <span class="split hero-split" role="img" aria-label="{handPct}% your effort, {100 - handPct}% AI-assisted">
      <span class="hand" style:flex-grow={o.hand}></span>
      <span class="ai" style:flex-grow={o.ai}></span>
    </span>
    <span class="hero-key">
      <span><i class="k-hand"></i>{handPct}% your effort</span>
      <span><i class="k-ai"></i>{100 - handPct}% AI-assisted</span>
    </span>
  </div>

  <dl class="facts">
    <div>
      <dt>Top project</dt>
      <dd class="fact">{topProject.name}</dd>
      <dd class="fact-sub mono">{formatDuration(topProject.seconds)}</dd>
    </div>
    <div>
      <dt>Top language</dt>
      <dd class="fact">{topLanguage.name}</dd>
      <dd class="fact-sub mono">{share(topLanguage.seconds)}% of counted</dd>
    </div>
    <div>
      <dt>Top tool</dt>
      <dd class="fact">{topTool.name}</dd>
      <dd class="fact-sub mono">{share(topTool.seconds)}% of counted</dd>
    </div>
    <div>
      <dt>Best day</dt>
      <dd class="fact">{formatShortDay(o.bestDay.date)}</dd>
      <dd class="fact-sub mono">{formatDuration(o.bestDay.hand + o.bestDay.ai)}</dd>
    </div>
  </dl>
</section>

<div class="duo">
  <section class="card" aria-labelledby="projects-title">
    <div class="card-head">
      <div>
        <h2 id="projects-title" class="card-title">Projects</h2>
        <span class="card-sub">Counted time, longest first</span>
      </div>
      <span class="head-end">
        {#if sample}<span class="sample">Sample</span>{/if}
        <span class="key" aria-hidden="true"><i class="k-hand"></i>Effort <i class="k-ai"></i>AI-assisted</span>
      </span>
    </div>
    <ProjectBars rows={o.projects} />
    <a class="more" href="/projects">All projects</a>
  </section>

  <section class="card" aria-labelledby="split-title">
    <div class="card-head">
      <div>
        <h2 id="split-title" class="card-title">Where the time went</h2>
        <span class="card-sub">{o.activeDays} active day{o.activeDays === 1 ? '' : 's'}, {formatDuration(o.activeDays ? o.counted / o.activeDays : 0)} on each</span>
      </div>
      {#if sample}<span class="sample">Sample</span>{/if}
    </div>
    <TimeDonut hand={o.hand} ai={o.ai} away={o.away} size={168} />
  </section>
</div>

<div class="duo duo--even">
  {#each [{ id: 'lang', title: 'Languages', rows: o.languages }, { id: 'tools', title: 'Tools', rows: o.tools }] as list (list.id)}
    {@const peak = Math.max(...list.rows.map((r) => r.seconds), 1)}
    <section class="card" aria-labelledby="{list.id}-title">
      <div class="card-head">
        <h2 id="{list.id}-title" class="card-title card-title--sm">{list.title}</h2>
        {#if sample}<span class="sample">Sample</span>{/if}
      </div>
      <ul class="ranks">
        {#each list.rows as r, i (r.name)}
          <li class:first={i === 0}>
            <span class="r-name">{r.name}</span>
            <span class="r-track"><span class="r-bar" style:width="{(r.seconds / peak) * 100}%"></span></span>
            <span class="r-pct mono">{share(r.seconds)}%</span>
            <span class="r-dur mono">{formatDuration(r.seconds)}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/each}
</div>

<div class="duo duo--cal">
  <section class="card" aria-labelledby="cal-title">
    <div class="card-head">
      <div>
        <h2 id="cal-title" class="card-title">Every day</h2>
        <span class="card-sub">Since you started tracking. The selected range stays bright.</span>
      </div>
      {#if sample}<span class="sample">Sample</span>{/if}
    </div>
    <ActivityCalendar days={history} {from} />
  </section>

  <section class="card habits" aria-labelledby="habits-title">
    <div class="card-head">
      <h2 id="habits-title" class="card-title card-title--sm">Habits</h2>
      {#if sample}<span class="sample">Sample</span>{/if}
    </div>
    <div class="streak">
      <span class="streak-value">{streak.current}</span>
      <span class="streak-label">day{streak.current === 1 ? '' : 's'} in a row</span>
    </div>
    <dl class="kv">
      <div><dt>Longest run</dt><dd class="mono">{streak.best} days</dd></div>
      <div><dt>Busiest day</dt><dd>{busiestWeekday.name}s</dd></div>
      <div><dt>Typical {busiestWeekday.name}</dt><dd class="mono">{formatDuration(busiestWeekday.seconds)}</dd></div>
    </dl>
  </section>
</div>

<div class="duo duo--even">
  <section class="card" aria-labelledby="steer-title">
    <div class="card-head">
      <div>
        <h2 id="steer-title" class="card-title card-title--sm">How you steer</h2>
        <span class="card-sub">How well the agent's work lands</span>
      </div>
      {#if sample}<span class="sample">Sample</span>{/if}
    </div>
    <div class="steer">
      <div>
        <span class="steer-value">{o.steering.reprompts}</span>
        <span class="steer-label">reprompts per task</span>
        <span class="steer-note">down from {o.steering.repromptsBefore}</span>
      </div>
      <div>
        <span class="steer-value">{o.steering.keptAi}%</span>
        <span class="steer-label">AI code kept</span>
        <span class="steer-note">still there a week later</span>
      </div>
      <div>
        <span class="steer-value">{o.steering.checkins}</span>
        <span class="steer-label">check-ins</span>
        <span class="steer-note">answered for Byte</span>
      </div>
    </div>
  </section>

  <section class="card" aria-labelledby="tokens-title">
    <div class="card-head">
      <div>
        <h2 id="tokens-title" class="card-title card-title--sm">Tokens and cost</h2>
        <span class="card-sub">All models</span>
      </div>
      {#if sample}<span class="sample">Sample</span>{/if}
    </div>
    <dl class="kv money">
      <div><dt>Tokens</dt><dd class="mono">{o.tokens.total}</dd></div>
      <div><dt>At API prices</dt><dd class="mono">{o.tokens.apiPrice}</dd></div>
      <div class="paid"><dt>What you paid</dt><dd class="mono">{o.tokens.paid}</dd></div>
    </dl>
    <p class="card-sub">Your subscription, split across the time you used it.</p>
  </section>
</div>

<style>
  /* ---- the dark headline panel ---- */

  .hero {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.15fr);
    gap: 40px;
    padding: 32px;
    border-radius: var(--r-card);
    background: var(--field);
    color: var(--field-ink);
  }

  .total {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 10px;
    min-width: 0;
  }

  .hero-label {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 14px;
    color: var(--field-muted);
  }

  .sample--field {
    background: var(--field-line);
    color: var(--field-muted);
  }

  .hero-value {
    font-size: clamp(48px, 6vw, 76px);
    line-height: 1;
    font-weight: 500;
    letter-spacing: -0.05em;
    font-variant-numeric: tabular-nums;
  }

  .hero-split {
    height: 10px;
    margin-top: 10px;
    max-width: 440px;
  }

  .hero-split > span {
    border-radius: 3px;
  }

  .hero .split .hand {
    background: var(--field-ink);
  }

  .hero-key {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 18px;
    font-size: 13px;
    color: var(--field-muted);
  }

  .hero-key span {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .hero-key i {
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }

  .hero .k-hand {
    background: var(--field-ink);
  }

  .facts {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    margin: 0;
    border-left: 1px solid var(--field-line);
  }

  .facts > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding: 18px 0 18px 28px;
  }

  .facts > div:nth-child(-n + 2) {
    border-bottom: 1px solid var(--field-line);
  }

  .facts dt {
    font-size: 13px;
    color: var(--field-muted);
  }

  .facts dd {
    margin: 0;
  }

  .fact {
    font-size: 24px;
    font-weight: 500;
    letter-spacing: -0.03em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fact-sub {
    font-size: 12px;
    color: var(--field-muted);
  }

  /* ---- rows ---- */

  .duo {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr);
    gap: var(--s-4);
    align-items: stretch;
  }

  .duo--even {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .duo--cal {
    grid-template-columns: minmax(0, 2.2fr) minmax(240px, 1fr);
  }

  .head-end {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
  }

  .key {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
  }

  .key i {
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }

  .key .k-ai {
    margin-left: 6px;
  }

  .k-hand {
    background: var(--ink);
  }

  .k-ai {
    background: var(--accent);
  }

  .more {
    margin-top: auto;
    align-self: flex-start;
    font-size: 14px;
    padding: 6px 0;
  }

  /* ---- languages and tools ---- */

  .ranks {
    list-style: none;
    margin: 0;
    padding: 0;
    container-type: inline-size;
  }

  /* Narrow cards drop the duration column so the bars keep their length. */
  @container (max-width: 400px) {
    .ranks li {
      grid-template-columns: minmax(72px, 100px) minmax(0, 1fr) 40px;
    }

    .r-dur {
      display: none;
    }
  }

  .ranks li {
    display: grid;
    grid-template-columns: minmax(80px, 116px) minmax(0, 1fr) 40px 64px;
    align-items: center;
    gap: 12px;
    min-height: 40px;
    font-size: 14px;
  }

  .ranks li + li {
    border-top: 1px solid var(--line);
  }

  .r-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .first .r-name {
    font-weight: 600;
  }

  .r-track {
    display: flex;
    height: 8px;
    border-radius: 4px;
    background: var(--raised);
  }

  .r-bar {
    min-width: 4px;
    border-radius: 4px;
    background: var(--neutral);
  }

  .first .r-bar {
    background: var(--ink);
  }

  .r-pct,
  .r-dur {
    font-size: 13px;
    text-align: right;
  }

  .r-dur {
    color: var(--muted);
  }

  /* ---- habits ---- */

  .habits {
    justify-content: space-between;
  }

  .streak {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }

  .streak-value {
    font-size: 64px;
    line-height: 1;
    font-weight: 500;
    letter-spacing: -0.05em;
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }

  .streak-label {
    font-size: 15px;
    font-weight: 500;
  }

  .habits .kv dt {
    color: var(--ink);
  }

  /* ---- steering and cost ---- */

  .steer {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 16px;
  }

  .steer > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .steer-value {
    font-size: 32px;
    line-height: 1.1;
    font-weight: 500;
    letter-spacing: -0.04em;
    font-variant-numeric: tabular-nums;
  }

  .steer-label {
    font-size: 14px;
    font-weight: 500;
  }

  .steer-note {
    font-size: 12px;
    color: var(--muted);
  }

  .money dt {
    color: var(--ink);
  }

  .money dd {
    font-size: 15px;
  }

  .money .paid dt {
    font-weight: 600;
  }

  .money .paid dd {
    color: var(--accent);
    font-weight: 500;
  }

  @media (max-width: 1080px) {
    .hero,
    .duo:not(.duo--even) {
      grid-template-columns: minmax(0, 1fr);
    }

    .facts {
      border-left: 0;
      border-top: 1px solid var(--field-line);
    }

    .facts > div {
      padding: 18px 16px 18px 0;
    }
  }

  @media (max-width: 760px) {
    .duo--even {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .page-title {
      font-size: 34px;
    }

    .hero {
      padding: 24px 20px;
      gap: 24px;
    }

    .card {
      padding: 20px;
    }

    .steer-value {
      font-size: 26px;
    }
  }
</style>
