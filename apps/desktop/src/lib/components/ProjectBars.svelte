<script lang="ts" module>
  export interface BarRow {
    name: string | null;
    hand: number;
    ai: number;
  }
</script>

<script lang="ts">
  import { formatDuration } from '$lib/api';
  import { projectHref } from '$lib/dashboard';

  // Effort per project, longest first: Hands-on (ink) then Watching (accent).
  // Bars share one scale, so lengths compare across rows. A real project's row opens its page.
  let { rows, limit = 6 }: { rows: BarRow[]; limit?: number } = $props();

  type Shown = BarRow & { more?: boolean };
  const sorted = $derived(
    [...rows].filter((r) => r.hand + r.ai > 0).sort((a, b) => b.hand + b.ai - (a.hand + a.ai))
  );
  const shown = $derived.by((): Shown[] => {
    if (sorted.length <= limit) return sorted;
    const rest = sorted.slice(limit - 1);
    return [
      ...sorted.slice(0, limit - 1),
      {
        name: `${rest.length} more`,
        hand: rest.reduce((t, r) => t + r.hand, 0),
        ai: rest.reduce((t, r) => t + r.ai, 0),
        more: true
      }
    ];
  });
  const linkable = (r: Shown) => !!r.name && !r.more && r.name !== 'No project';
  const max = $derived(Math.max(1, ...shown.map((r) => r.hand + r.ai)));

  let active = $state<number | null>(null);
</script>

{#if shown.length === 0}
  <p class="empty">No effort yet. Projects show up here as you work.</p>
{:else}
  <ul class="bars">
    {#each shown as r, i (r.name ?? i)}
      {@const total = r.hand + r.ai}
      {@const share = Math.round((r.hand / total) * 100)}
      <li
        class:dim={active !== null && active !== i}
        class:linked={linkable(r)}
        onpointerenter={() => (active = i)}
        onpointerleave={() => (active = null)}
      >
        <span class="name">
          {#if linkable(r) && r.name}
            <a class="title" href={projectHref(r.name)}>{r.name}</a>
          {:else}
            <span class="title" class:none={!r.name || r.name === 'No project'}>{r.name ?? 'No project'}</span>
          {/if}
          <span class="share">{share}% hands-on</span>
        </span>
        <span class="track">
          <span
            class="bar"
            style:width="{(total / max) * 100}%"
            role="img"
            aria-label="{formatDuration(r.hand)} hands-on, {formatDuration(r.ai)} watching"
          >
            {#if r.hand > 0}<span class="hand" style:flex-grow={r.hand} title="Hands-on: {formatDuration(r.hand)}"></span>{/if}
            {#if r.ai > 0}<span class="ai" style:flex-grow={r.ai} title="Watching: {formatDuration(r.ai)}"></span>{/if}
          </span>
        </span>
        <span class="mono dur">{formatDuration(total)}</span>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .bars {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  li {
    display: grid;
    grid-template-columns: minmax(96px, 150px) minmax(0, 1fr) 64px;
    align-items: center;
    gap: 16px;
    min-height: 48px;
    transition: opacity var(--m-in) var(--ease);
  }

  .dim {
    opacity: 0.4;
  }

  .name {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.3;
  }

  .title {
    font-size: 14px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title.none {
    font-weight: 500;
    color: var(--muted);
  }

  /* A project's whole row opens its page: the name's link stretches over it. */
  li.linked {
    position: relative;
  }

  a.title {
    color: var(--ink);
    text-decoration: underline;
    text-decoration-color: transparent;
    text-underline-offset: 3px;
    transition: text-decoration-color var(--m-out) var(--ease);
  }

  a.title::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: var(--r-control);
  }

  a.title:focus-visible {
    outline: none;
  }

  a.title:focus-visible::after {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  @media (hover: hover) and (pointer: fine) {
    li.linked:hover a.title {
      color: var(--ink);
      text-decoration-color: currentColor;
      transition-duration: var(--m-in);
    }
  }

  .share {
    font-size: 12px;
    color: var(--muted);
  }

  .track {
    display: flex;
    height: 22px;
  }

  .bar {
    display: flex;
    gap: 2px;
    min-width: 6px;
  }

  .bar > span {
    min-width: 3px;
    border-radius: 2px;
  }

  .bar > span:first-child {
    border-radius: var(--r-bar) 2px 2px var(--r-bar);
  }

  .bar > span:last-child {
    border-radius: 2px var(--r-bar) var(--r-bar) 2px;
  }

  .bar > span:only-child {
    border-radius: var(--r-bar);
  }

  .hand {
    background: var(--ink);
  }

  .ai {
    background: var(--accent);
  }

  .dur {
    font-size: 13px;
    text-align: right;
  }

  .empty {
    font-size: 14px;
    color: var(--muted);
    padding: 16px 0;
  }

  @media (max-width: 520px) {
    li {
      grid-template-columns: minmax(0, 1fr) 64px;
      gap: 6px 12px;
      padding-bottom: 10px;
    }

    .track {
      grid-column: 1 / -1;
      grid-row: 2;
    }
  }
</style>
