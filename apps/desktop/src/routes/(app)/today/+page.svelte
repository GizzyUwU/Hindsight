<script lang="ts">
  import { formatDay, formatDuration, isoDay, openNote } from '$lib/api';
  import { live, refresh } from '$lib/live.svelte';
  import * as mock from '$lib/mock';
  import DaemonDown from '$lib/components/DaemonDown.svelte';
  import ProjectBars from '$lib/components/ProjectBars.svelte';
  import Timeline from '$lib/components/Timeline.svelte';
  import TimeDonut from '$lib/components/TimeDonut.svelte';

  // Only today. Time split and projects are live; the timeline and notes are still sample data.
  const sample = $derived(live.inApp);
  const recap = $derived(live.inApp ? live.recap : mock.recapToday);

  const day = $derived(recap?.date ?? isoDay(new Date()));
  const hand = $derived(recap?.human_seconds ?? 0);
  const ai = $derived(recap?.ai_assisted_seconds ?? 0);
  const away = $derived(recap?.unattended_seconds ?? 0);
  const counted = $derived(hand + ai);
  const projectRows = $derived(
    (recap?.projects ?? []).map((p) => ({ name: p.project, hand: p.human_seconds, ai: p.ai_assisted_seconds }))
  );

  const timelineCounted = mock.today.sessions
    .filter((s) => s.counted)
    .reduce((t, s) => {
      const [ah, am] = s.start.split(':').map(Number);
      const [bh, bm] = s.end.split(':').map(Number);
      return t + (bh * 60 + bm - ah * 60 - am) * 60;
    }, 0);

  function note() {
    if (live.inApp) void openNote();
  }
</script>

<svelte:head><title>Today · Hindsight</title></svelte:head>

<header class="page-head">
  <div>
    <span class="eyebrow">{formatDay(day)}</span>
    <h1 class="page-title">Today</h1>
  </div>
</header>

{#if live.error}
  <DaemonDown onretry={refresh} />
{/if}

<div class="top">
  <section class="card" aria-labelledby="time-title">
    <div class="card-head">
      <div>
        <h2 id="time-title" class="card-title">Time today</h2>
        <span class="card-sub">
          {counted === 0
            ? 'Counting starts with your first prompt or keystroke'
            : away
              ? 'Agent time while you were away is shown, never counted'
              : 'All of it with you at the computer'}
        </span>
      </div>
    </div>
    <TimeDonut {hand} {ai} {away} />
  </section>

  <section class="card" aria-labelledby="proj-title">
    <div class="card-head">
      <div>
        <h2 id="proj-title" class="card-title">Projects today</h2>
        <span class="card-sub">{formatDuration(counted)} counted across {projectRows.filter((r) => r.hand + r.ai > 0).length || 'no'} project{projectRows.filter((r) => r.hand + r.ai > 0).length === 1 ? '' : 's'}</span>
      </div>
      <span class="key" aria-hidden="true"><i class="k-hand"></i>Effort<i class="k-ai"></i>AI-assisted</span>
    </div>
    <ProjectBars rows={projectRows} />
  </section>
</div>

<div class="row">
  <section class="card timeline-card" aria-labelledby="timeline-title">
    <div class="card-head">
      <div class="title-group">
        <h2 id="timeline-title" class="card-title">Timeline</h2>
        <span class="mono counted">{formatDuration(timelineCounted)} counted</span>
      </div>
      {#if sample}<span class="sample">Sample</span>{/if}
    </div>

    <Timeline sessions={mock.today.sessions} markers={mock.today.markers} now={mock.today.now} />

    <dl class="stats">
      <div><dt>prompts</dt><dd>{mock.today.stats.prompts}</dd></div>
      <div><dt>diffs reviewed</dt><dd>{mock.today.stats.diffsReviewed}</dd></div>
      <div><dt>check-ins</dt><dd>{recap?.checkins ?? mock.today.stats.checkins}</dd></div>
      <div><dt>commits</dt><dd>{mock.today.stats.commits}</dd></div>
      <div><dt>agent running</dt><dd>{formatDuration(mock.today.stats.agentSeconds)}</dd></div>
    </dl>
  </section>

  <section class="card byte-card" aria-labelledby="notes-title">
    <div class="byte-line">
      <img src="/byte/byte-happy.png" alt="" width="88" height="84" draggable="false" />
      <p>{mock.byte.line}</p>
    </div>
    <div>
      <div class="card-head notes-head">
        <h2 id="notes-title" class="notes-title">Your notes today</h2>
        {#if sample}<span class="sample">Sample</span>{/if}
      </div>
      <ul class="notes">
        {#each mock.byte.notes as n (n.at)}
          <li><span class="mono">{n.at}</span><span>{n.text}</span></li>
        {/each}
      </ul>
    </div>
    <button class="btn btn--block note-btn" type="button" onclick={note}>Write a note</button>
  </section>
</div>

<style>
  .top {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr);
    gap: var(--s-4);
    align-items: stretch;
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

  .key i + i,
  .k-ai {
    margin-left: 8px;
  }

  .k-hand {
    background: var(--ink);
  }

  .k-ai {
    background: var(--accent);
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(300px, 1fr);
    gap: var(--s-4);
    align-items: stretch;
  }

  .title-group {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 12px;
  }

  .counted {
    font-size: 13px;
    color: var(--accent);
  }

  .timeline-card {
    gap: 20px;
  }

  .stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(96px, 1fr));
    gap: var(--s-3) 0;
    margin: auto 0 0;
    padding-top: 16px;
    border-top: 1px solid var(--line);
  }

  .stats div {
    display: flex;
    flex-direction: column-reverse;
    gap: 2px;
  }

  .stats dd {
    margin: 0;
    font-size: 22px;
    font-weight: 500;
    letter-spacing: -0.03em;
  }

  .stats dt {
    font-size: 13px;
    color: var(--muted);
  }

  /* ---- Byte ---- */

  .byte-line {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .byte-line img {
    width: 88px;
    height: auto;
    flex-shrink: 0;
  }

  .byte-line p {
    font-size: 16px;
    line-height: 23px;
    font-weight: 500;
    text-wrap: pretty;
  }

  .notes-head {
    margin-bottom: 6px;
    align-items: center;
  }

  .notes-title {
    font-size: 15px;
    font-weight: 600;
  }

  .notes {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .notes li {
    display: grid;
    grid-template-columns: 44px 1fr;
    gap: 12px;
    padding: 10px 0;
    border-top: 1px solid var(--line);
    font-size: 14px;
    line-height: 20px;
  }

  .notes li:last-child {
    border-bottom: 1px solid var(--line);
  }

  .notes .mono {
    padding-top: 1px;
    font-size: 12px;
    color: var(--muted);
  }

  .note-btn {
    margin-top: auto;
  }

  @media (max-width: 1080px) {
    .top,
    .row {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .page-title {
      font-size: 34px;
    }

    .card {
      padding: 20px;
    }
  }
</style>
