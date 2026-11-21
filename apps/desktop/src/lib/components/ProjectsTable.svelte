<script lang="ts">
  import { formatDuration, localDate } from '$lib/api';
  import type { Project } from '$lib/mock';

  /** `end` is the last sparkline day (today); labels count back from it. */
  let { projects, end = null }: { projects: Project[]; end?: string | null } = $props();

  // Every sparkline shares one scale so projects compare at a glance.
  const peak = $derived(Math.max(1, ...projects.flatMap((p) => p.last7)));
  const days = $derived.by(() => {
    const last = end ? localDate(end) : new Date(2026, 10, 21);
    return Array.from({ length: 7 }, (_, i) => {
      const d = new Date(last);
      d.setDate(d.getDate() - 6 + i);
      return d.toLocaleDateString('en-GB', { weekday: 'short' });
    });
  });
</script>

<div class="scroll">
  <table>
    <thead>
      <tr>
        <th scope="col">Project</th>
        <th scope="col">Effort</th>
        <th scope="col">Last 7 days</th>
        <th scope="col">Hands-on / Watching</th>
        <th scope="col">Kept AI code</th>
        <th scope="col">Reprompts per session</th>
        <th scope="col" class="end">Last active</th>
      </tr>
    </thead>
    <tbody>
      {#each projects as p (p.name)}
        <tr>
          <td>
            <b>{p.name}</b>
            <span class="stack mono">{p.stack.join(' · ')}</span>
          </td>
          <td class="mono">{formatDuration(p.countedSeconds)}</td>
          <td>
            <span class="spark" role="img" aria-label="Minutes per day: {p.last7.join(', ')}">
              {#each p.last7 as m, i (i)}
                <span
                  class:empty={m === 0}
                  style:height="{m === 0 ? 2 : Math.max(3, (m / peak) * 28)}px"
                  title="{days[i]}: {formatDuration(m * 60)}"
                ></span>
              {/each}
            </span>
          </td>
          <td>
            <span class="split-cell">
              <span class="split" aria-hidden="true">
                <span class="hand" style:flex-grow={p.handShare}></span>
                <span class="ai" style:flex-grow={100 - p.handShare}></span>
              </span>
              <span class="mono muted">{p.handShare}/{100 - p.handShare}</span>
            </span>
          </td>
          <td class="mono">{p.keptAi ? `${p.keptAi}%` : '–'}</td>
          <td class="mono">{p.reprompts ? p.reprompts.toFixed(1) : '–'}</td>
          <td class="end muted">{p.lastActive}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .scroll {
    overflow-x: auto;
    margin: 0 -24px;
    padding: 0 24px;
  }

  table {
    width: 100%;
    min-width: 820px;
    border-collapse: collapse;
    font-size: 14px;
  }

  th {
    padding: 10px 12px;
    border-bottom: 1px solid var(--line);
    font-size: 13px;
    font-weight: 500;
    color: var(--muted);
    text-align: left;
    white-space: nowrap;
  }

  td {
    padding: 14px 12px;
    border-bottom: 1px solid var(--line);
    vertical-align: middle;
  }

  tbody tr:last-child td {
    border-bottom: 0;
  }

  th:first-child,
  td:first-child {
    padding-left: 0;
  }

  .end {
    padding-right: 0;
    text-align: right;
  }

  b {
    display: block;
    font-weight: 600;
  }

  .stack {
    font-size: 12px;
    color: var(--muted);
  }

  .muted {
    color: var(--muted);
  }

  .spark {
    display: flex;
    align-items: flex-end;
    gap: 3px;
    height: 28px;
  }

  .spark span {
    width: 6px;
    border-radius: 2px;
    background: var(--ink);
  }

  .spark .empty {
    background: var(--faint);
  }

  .split-cell {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .split-cell .split {
    width: 96px;
  }

  .split-cell .mono {
    font-size: 12px;
  }
</style>
