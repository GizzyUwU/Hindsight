<script lang="ts">
  import { formatDuration } from '$lib/api';
  import { dashboard, historyMessage, live } from '$lib/live.svelte';
  import * as mock from '$lib/mock';
  import { projectHref } from '$lib/dashboard';
  import ProjectsTable from '$lib/components/ProjectsTable.svelte';

  const d = $derived(dashboard());
  const recap = $derived(live.inApp ? live.recap : mock.recapToday);
  const todayRows = $derived(
    (recap?.projects ?? [])
      .map((p) => ({ ...p, counted: p.human_seconds + p.ai_assisted_seconds }))
      .sort((a, b) => b.counted - a.counted)
  );
  const max = $derived(Math.max(1, ...todayRows.map((p) => p.counted)));
</script>

<svelte:head><title>Projects · Hindsight</title></svelte:head>

<header class="page-head">
  <div>
    <span class="eyebrow">Today and the last 7 days</span>
    <h1 class="page-title">Projects</h1>
  </div>
</header>

<section class="card" aria-labelledby="today-title">
  <div class="card-head">
    <div>
      <h2 id="today-title" class="card-title">Today</h2>
      <span class="card-sub">Effort per project. Hatched time is Unattended: the agent ran with nobody there, so it isn’t counted.</span>
    </div>
  </div>

  {#if todayRows.length === 0}
    <p class="empty">Projects show up here once something counts today.</p>
  {:else}
    <ul class="today">
      {#each todayRows as p (p.project ?? '')}
        <li>
          {#if p.project}
            <a class="name" href={projectHref(p.project)}>{p.project}</a>
          {:else}
            <span class="name none">No project</span>
          {/if}
          <span class="bar" aria-hidden="true">
            {#if p.human_seconds}<span class="hand" style:width="{(p.human_seconds / max) * 100}%"></span>{/if}
            {#if p.ai_assisted_seconds}<span class="ai" style:width="{(p.ai_assisted_seconds / max) * 100}%"></span>{/if}
            {#if p.unattended_seconds}<span class="away hatched" style:width="{(p.unattended_seconds / max) * 100}%"></span>{/if}
          </span>
          <span class="time mono">{formatDuration(p.counted)}</span>
          <span class="detail">
            {formatDuration(p.human_seconds)} hands-on, {formatDuration(p.ai_assisted_seconds)} watching{#if p.unattended_seconds}, {formatDuration(p.unattended_seconds)} unattended{/if}
          </span>
        </li>
      {/each}
    </ul>
    <div class="legend" aria-hidden="true">
      <span><i class="k hand"></i>Hands-on</span>
      <span><i class="k ai"></i>Watching</span>
      <span><i class="k hatched"></i>Unattended, not counted</span>
    </div>
  {/if}
</section>

<section class="card" aria-labelledby="all-title">
  <div class="card-head">
    <div class="title-group">
      <h2 id="all-title" class="card-title">Last 7 days</h2>
    </div>
  </div>
  {#if !d}
    <p class="empty">{historyMessage()}</p>
  {:else if d.projects.length === 0}
    <p class="empty">No project has counted time in the last 7 days.</p>
  {:else}
    <ProjectsTable projects={d.projects} end={d.end} />
  {/if}
</section>

<style>
  .title-group {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .card-sub {
    display: block;
    margin-top: 4px;
  }

  .empty {
    color: var(--muted);
  }

  .today {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .today li {
    display: grid;
    grid-template-columns: 160px minmax(0, 1fr) 72px;
    grid-template-areas:
      'name bar time'
      '. detail .';
    align-items: center;
    gap: 4px 16px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }

  .name {
    grid-area: name;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  a.name {
    color: var(--ink);
    text-decoration: underline;
    text-decoration-color: transparent;
    text-underline-offset: 4px;
    transition: text-decoration-color var(--m-out) var(--ease);
  }

  @media (hover: hover) and (pointer: fine) {
    a.name:hover {
      color: var(--ink);
      text-decoration-color: currentColor;
      transition-duration: var(--m-in);
    }
  }

  .name.none {
    color: var(--muted);
    font-weight: 500;
  }

  .bar {
    grid-area: bar;
    display: flex;
    gap: 2px;
    height: 10px;
  }

  .bar span {
    min-width: 3px;
    border-radius: 3px;
  }

  .hand {
    background: var(--ink);
  }

  .ai {
    background: var(--accent);
  }

  .away {
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }

  .time {
    grid-area: time;
    text-align: right;
    font-size: 14px;
  }

  .detail {
    grid-area: detail;
    font-size: 13px;
    color: var(--muted);
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 16px;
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

  .k.hatched {
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }

  @media (max-width: 640px) {
    .today li {
      grid-template-columns: minmax(0, 1fr) auto;
      grid-template-areas:
        'name time'
        'bar bar'
        'detail detail';
    }
  }
</style>
