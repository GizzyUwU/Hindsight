<script lang="ts">
  import { formatDay, takeSnapshot } from '$lib/api';
  import { live } from '$lib/live.svelte';
  import * as mock from '$lib/mock';

  let saving = $state(false);

  const byDay = $derived(
    Object.entries(
      mock.snapshots.reduce<Record<string, mock.Snapshot[]>>((acc, s) => {
        (acc[s.date] ??= []).push(s);
        return acc;
      }, {})
    )
  );

  async function add() {
    if (!live.inApp) return;
    saving = true;
    try {
      await takeSnapshot(); // Byte confirms in its popup
    } finally {
      saving = false;
    }
  }
</script>

<svelte:head><title>Snapshots · Hindsight</title></svelte:head>

<header class="page-head">
  <div>
    <span class="eyebrow">{mock.snapshots.length} this week</span>
    <h1 class="page-title">Snapshots</h1>
  </div>
  <div class="page-actions">
    <button class="btn btn--primary" type="button" onclick={add} disabled={saving}>
      {saving ? 'Saving…' : 'Add snapshot'}
    </button>
  </div>
</header>

<section class="intro">
  <img src="/byte/byte-nerd.png" alt="" width="72" height="69" draggable="false" />
  <p>
    A snapshot pins your repo’s state to the stretch of work you’re in and syncs with your time.
    Take one when something works.
  </p>
</section>

<section class="card" aria-labelledby="list-title">
  <div class="card-head">
    <h2 id="list-title" class="visually-hidden">All snapshots</h2>
    {#if live.inApp}<span class="sample">Sample</span>{/if}
  </div>
  {#each byDay as [date, items] (date)}
    <div class="day">
      <h3>{formatDay(date)}</h3>
      <ul>
        {#each items as s (s.date + s.at)}
          <li>
            <span class="at mono">{s.at}</span>
            <span class="what">
              <b>{s.project}</b>
              <span class="mono ref">{s.branch} @ {s.commit}</span>
            </span>
            <span class="files">{s.filesChanged} file{s.filesChanged === 1 ? '' : 's'} changed</span>
            <span class="window mono">{s.window}</span>
          </li>
        {/each}
      </ul>
    </div>
  {/each}
</section>

<style>
  .intro {
    display: flex;
    align-items: center;
    gap: 16px;
    max-width: 640px;
  }

  .intro img {
    width: 72px;
    height: auto;
    flex-shrink: 0;
  }

  .intro p {
    font-size: 15px;
    color: var(--muted);
    text-wrap: pretty;
  }

  .card-head:has(.sample) {
    justify-content: flex-end;
    margin-bottom: -8px;
  }

  .card-head:not(:has(.sample)) {
    display: none;
  }

  .day + .day {
    margin-top: 8px;
  }

  h3 {
    font-size: 15px;
    font-weight: 600;
    margin-bottom: 6px;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  li {
    display: grid;
    grid-template-columns: 56px minmax(0, 1fr) 140px 110px;
    align-items: center;
    gap: 16px;
    min-height: 56px;
    padding: 8px 0;
    border-top: 1px solid var(--line);
    font-size: 14px;
  }

  .at {
    font-size: 13px;
    color: var(--muted);
  }

  .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .what b {
    font-weight: 600;
  }

  .ref {
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .files {
    color: var(--muted);
  }

  .window {
    font-size: 13px;
    text-align: right;
    color: var(--accent);
  }

  @media (max-width: 640px) {
    li {
      grid-template-columns: 48px minmax(0, 1fr) auto;
    }

    .files {
      display: none;
    }
  }
</style>
