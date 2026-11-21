<script lang="ts" module>
  export interface BarRow {
    name: string | null;
    hand: number;
    ai: number;
  }
</script>

<script lang="ts">
  import { formatDuration } from '$lib/api';

  // Counted time per project, longest first: your effort (ink) then AI-assisted (accent).
  // Bars share one scale, so lengths compare across rows.
  let { rows, limit = 6 }: { rows: BarRow[]; limit?: number } = $props();

  const sorted = $derived(
    [...rows].filter((r) => r.hand + r.ai > 0).sort((a, b) => b.hand + b.ai - (a.hand + a.ai))
  );
  const shown = $derived.by(() => {
    if (sorted.length <= limit) return sorted;
    const rest = sorted.slice(limit - 1);
    return [
      ...sorted.slice(0, limit - 1),
      {
        name: `${rest.length} more`,
        hand: rest.reduce((t, r) => t + r.hand, 0),
        ai: rest.reduce((t, r) => t + r.ai, 0)
      }
    ];
  });
  const max = $derived(Math.max(1, ...shown.map((r) => r.hand + r.ai)));

  let active = $state<number | null>(null);
</script>

{#if shown.length === 0}
  <p class="empty">Nothing counted yet. Projects show up here as you work.</p>
{:else}
  <ul class="bars">
    {#each shown as r, i (r.name ?? i)}
      {@const total = r.hand + r.ai}
      {@const share = Math.round((r.hand / total) * 100)}
      <li
        class:dim={active !== null && active !== i}
        onpointerenter={() => (active = i)}
        onpointerleave={() => (active = null)}
      >
        <span class="name">
          <span class="title" class:none={!r.name}>{r.name ?? 'No project'}</span>
          <span class="share">{share}% effort</span>
        </span>
        <span class="track">
          <span
            class="bar"
            style:width="{(total / max) * 100}%"
            role="img"
            aria-label="{formatDuration(r.hand)} your effort, {formatDuration(r.ai)} AI-assisted"
          >
            {#if r.hand > 0}<span class="hand" style:flex-grow={r.hand} title="Your effort: {formatDuration(r.hand)}"></span>{/if}
            {#if r.ai > 0}<span class="ai" style:flex-grow={r.ai} title="AI-assisted: {formatDuration(r.ai)}"></span>{/if}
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
