<script lang="ts">
  import { formatDuration, formatShortDay, isoDay, localDate } from '$lib/api';
  import { dashboard, historyMessage } from '$lib/live.svelte';

  let range = $state<'week' | 'month'>('week');

  const dash = $derived(dashboard());
  const end = $derived(dash?.end ?? isoDay(new Date()));
  const days = $derived(dash ? dash.recaps(range === 'week' ? 7 : 30) : []);
  const oldestFirst = $derived([...days].reverse());

  const total = $derived(days.reduce((t, d) => t + d.handSeconds + d.aiSeconds, 0));
  const hand = $derived(days.reduce((t, d) => t + d.handSeconds, 0));
  const active = $derived(days.filter((d) => d.handSeconds + d.aiSeconds > 0).length);
  const peak = $derived(Math.max(1, ...days.map((d) => d.handSeconds + d.aiSeconds)));
  // A round gridline above the tallest day: 1h, 2h, 3h…
  const ceiling = $derived(Math.max(1, Math.ceil(peak / 3600)) * 3600);

  const label = (iso: string) =>
    range === 'week'
      ? localDate(iso).toLocaleDateString('en-GB', { weekday: 'short' })
      : String(localDate(iso).getDate());
</script>

<svelte:head><title>Recaps · Hindsight</title></svelte:head>

<header class="page-head">
  <div>
    <span class="eyebrow">{oldestFirst[0] ? `${formatShortDay(oldestFirst[0].date)} – ${formatShortDay(end)}` : formatShortDay(end)}</span>
    <h1 class="page-title">Recaps</h1>
  </div>
  <div class="page-actions">
    <div class="segmented" role="group" aria-label="Range">
      <button type="button" aria-pressed={range === 'week'} onclick={() => (range = 'week')}>Week</button>
      <button type="button" aria-pressed={range === 'month'} onclick={() => (range = 'month')}>Month</button>
    </div>
  </div>
</header>

{#if !dash}
  <p class="not-yet">{historyMessage()}</p>
{:else}

<section class="card" aria-labelledby="chart-title">
  <div class="card-head">
    <div class="figures">
      <div>
        <h2 id="chart-title" class="card-sub">Effort</h2>
        <span class="figure">{formatDuration(total)}</span>
      </div>
      <div>
        <span class="card-sub">Per active day</span>
        <span class="figure figure--sm">{formatDuration(active ? total / active : 0)}</span>
      </div>
      <div>
        <span class="card-sub">Hands-on</span>
        <span class="figure figure--sm">{total ? Math.round((hand / total) * 100) : 0}%</span>
      </div>
    </div>
  </div>

  <div class="chart" class:chart--month={range === 'month'}>
    <span class="ceiling mono" aria-hidden="true">{formatDuration(ceiling)}</span>
    <div class="cols" role="img" aria-label="Effort per day. Details in the list below.">
      {#each oldestFirst as d (d.date)}
        {@const sum = d.handSeconds + d.aiSeconds}
        <div class="col" title="{formatShortDay(d.date)}: {formatDuration(sum)} ({formatDuration(d.handSeconds)} hands-on, {formatDuration(d.aiSeconds)} watching)">
          <div class="stack" style:height="{(sum / ceiling) * 100}%">
            {#if d.aiSeconds}<span class="ai" style:flex-grow={d.aiSeconds}></span>{/if}
            {#if d.handSeconds}<span class="hand" style:flex-grow={d.handSeconds}></span>{/if}
          </div>
          <span class="day mono" class:today={d.date === end}>{label(d.date)}</span>
        </div>
      {/each}
    </div>
  </div>

  <div class="legend" aria-hidden="true">
    <span><i class="k hand"></i>Hands-on</span>
    <span><i class="k ai"></i>Watching</span>
  </div>
</section>

<section class="card" aria-labelledby="days-title">
  <div class="card-head">
    <h2 id="days-title" class="card-title">Day by day</h2>
    <span class="card-sub">Summaries by your own Claude, from your notes and check-ins; newer days show the numbers until then</span>
  </div>
  <ol class="days">
    {#each days as d (d.date)}
      {@const sum = d.handSeconds + d.aiSeconds}
      <li class:off={sum === 0}>
        <span class="date">{d.date === end ? 'Today' : formatShortDay(d.date)}</span>
        <span class="sum mono">{formatDuration(sum)}</span>
        <p class="summary">{d.summary}</p>
        <span class="meta">
          {#if sum}
            {d.topProject ?? 'No project'} · {d.checkins} check-in{d.checkins === 1 ? '' : 's'}{#if d.awaySeconds}{' · '}{formatDuration(d.awaySeconds)} unattended{/if}
          {/if}
        </span>
      </li>
    {/each}
  </ol>
</section>
{/if}

<style>
  .figures {
    display: flex;
    flex-wrap: wrap;
    gap: 16px 40px;
  }

  .figures > div {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .figure {
    font-size: 36px;
    line-height: 1.1;
    font-weight: 500;
    letter-spacing: -0.035em;
  }

  .figure--sm {
    font-size: 22px;
    letter-spacing: -0.03em;
  }

  /* ---- chart ---- */

  .chart {
    position: relative;
    padding-top: 22px;
  }

  .ceiling {
    position: absolute;
    top: 0;
    left: 0;
    font-size: 11px;
    color: var(--muted);
  }

  .cols {
    display: flex;
    gap: 12px;
    height: 220px;
    padding-top: 1px;
    border-top: 1px dashed var(--line-strong);
  }

  .chart--month .cols {
    gap: 4px;
  }

  .col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    gap: 8px;
  }

  .stack {
    width: 100%;
    max-width: 44px;
    align-self: center;
    display: flex;
    flex-direction: column;
    gap: 2px;
    border-bottom: 1px solid var(--line);
  }

  .stack span {
    min-height: 2px;
  }

  .stack .ai {
    border-radius: 5px 5px 0 0;
  }

  .stack span:only-child {
    border-radius: 5px 5px 0 0;
  }

  .hand {
    background: var(--ink);
  }

  .ai {
    background: var(--accent);
  }

  .day {
    font-size: 11px;
    color: var(--muted);
    text-align: center;
  }

  .day.today {
    color: var(--ink);
    font-weight: 500;
  }

  /* month: label every 5th day so numbers never collide */
  .chart--month .col:not(:nth-child(5n + 1)):not(:last-child) .day {
    visibility: hidden;
  }

  .legend {
    display: flex;
    gap: 16px;
    font-size: 13px;
    color: var(--muted);
  }

  .legend span {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .k {
    width: 18px;
    height: 10px;
    border-radius: 3px;
  }

  /* ---- list ---- */

  .days {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .days li {
    display: grid;
    grid-template-columns: 120px 80px minmax(0, 1fr);
    grid-template-areas:
      'date sum summary'
      '. . meta';
    gap: 2px 16px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
    font-size: 14px;
  }

  .date {
    grid-area: date;
    font-weight: 600;
  }

  .sum {
    grid-area: sum;
  }

  .summary {
    grid-area: summary;
    text-wrap: pretty;
  }

  .meta {
    grid-area: meta;
    font-size: 13px;
    color: var(--muted);
  }

  .off .sum,
  .off .summary {
    color: var(--muted);
  }

  @media (max-width: 640px) {
    .days li {
      grid-template-columns: minmax(0, 1fr) auto;
      grid-template-areas:
        'date sum'
        'summary summary'
        'meta meta';
    }

    .cols {
      gap: 6px;
      height: 180px;
    }

    .chart--month .cols {
      gap: 2px;
    }
  }
</style>
