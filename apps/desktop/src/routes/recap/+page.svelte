<script lang="ts">
  import { onMount } from 'svelte';
  import { formatDuration, getRecap, inTauri, type Recap } from '$lib/api';

  let recap = $state<Recap | null>(null);
  let error = $state<string | null>(null);

  // Effort is everything that counts: your own time plus agent time while you were there.
  // Total adds agent time with no one there. The two never overlap.
  const effort = $derived(recap ? recap.human_seconds + recap.ai_assisted_seconds : 0);
  const total = $derived(recap ? effort + recap.unattended_seconds : 0);
  const share = (secs: number) => (total > 0 ? (secs / total) * 100 : 0);

  async function load() {
    if (!inTauri()) {
      recap = {
        date: 'demo',
        human_seconds: 5400,
        ai_assisted_seconds: 3600,
        unattended_seconds: 1800,
        checkins: 4,
        projects: [
          {
            project: 'hindsight',
            human_seconds: 5400,
            ai_assisted_seconds: 3600,
            unattended_seconds: 1800
          }
        ]
      };
      return;
    }
    try {
      recap = await getRecap();
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  onMount(() => {
    void load();
    const timer = setInterval(load, 30_000);
    return () => clearInterval(timer);
  });
</script>

<main>
  <h1>Today<span>{recap?.date ?? ''}</span></h1>

  {#if error}
    <p class="error" role="alert">
      Can’t reach the Hindsight daemon. Start it with <code>hindsight-daemon run</code>.
    </p>
  {:else if !recap}
    <p class="muted">Loading…</p>
  {:else}
    <div class="totals">
      <div>
        <strong class="human">{formatDuration(effort)}</strong>
        <span>Effort</span>
      </div>
      <div>
        <strong class="away">{formatDuration(recap.unattended_seconds)}</strong>
        <span>Agent running, no attention</span>
      </div>
      <div>
        <strong>{formatDuration(total)}</strong>
        <span>Total time</span>
      </div>
    </div>

    <div
      class="bar"
      role="img"
      aria-label={`${Math.round(share(effort))}% effort, ${Math.round(share(recap.unattended_seconds))}% agent running with no attention`}
    >
      <span class="h" style:width="{share(recap.human_seconds)}%"></span>
      <span class="a" style:width="{share(recap.ai_assisted_seconds)}%"></span>
      <span class="u" style:width="{share(recap.unattended_seconds)}%"></span>
    </div>
    <p class="muted note">
      Effort is your own time ({formatDuration(recap.human_seconds)}) plus agent time while you
      were at the computer ({formatDuration(recap.ai_assisted_seconds)}). Time with no keyboard
      or mouse input for 5 minutes doesn’t count. {recap.checkins}
      {recap.checkins === 1 ? 'check-in' : 'check-ins'} today.
    </p>

    <h2>Projects</h2>
    {#if recap.projects.length === 0}
      <p class="muted">Nothing counted yet. Hours only count while you’re paying attention.</p>
    {:else}
      <ul>
        {#each recap.projects as p (p.project ?? '(none)')}
          <li>
            <span class="name">{p.project ?? 'Unknown project'}</span>
            <span class="time">
              <span class="human">{formatDuration(p.human_seconds + p.ai_assisted_seconds)}</span>
              {#if p.unattended_seconds > 0}
                <span class="away">· {formatDuration(p.unattended_seconds)} no attention</span>
              {/if}
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</main>

<style>
  main {
    max-width: 30rem;
    margin: 0 auto;
    padding: 24px 20px 32px;
  }

  h1 {
    margin: 0 0 16px;
    font-size: 22px;
    display: flex;
    align-items: baseline;
    gap: 10px;
  }

  h1 span,
  .muted {
    color: var(--muted);
    font-size: 13px;
    font-weight: 400;
  }

  h2 {
    margin: 24px 0 8px;
    font-size: 13px;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .totals {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 12px;
  }

  .totals div {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 12px;
    display: flex;
    flex-direction: column;
  }

  .totals strong {
    font-size: 20px;
  }

  .totals span {
    font-size: 12px;
    color: var(--muted);
  }

  .human {
    color: var(--human);
  }

  .away {
    color: var(--muted);
  }

  .note {
    margin: 10px 0 0;
  }

  .bar {
    display: flex;
    height: 8px;
    margin-top: 14px;
    border-radius: 999px;
    overflow: hidden;
    background: var(--border);
  }

  .bar .h {
    background: var(--human);
  }

  .bar .a {
    background: var(--ai);
  }

  /* Uncounted time: hatched so it never reads as credit. */
  .bar .u {
    background: repeating-linear-gradient(
      45deg,
      var(--muted) 0 3px,
      transparent 3px 6px
    );
    opacity: 0.6;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  li {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 0;
    border-bottom: 1px solid var(--border);
  }

  .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .time {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .error {
    background: color-mix(in srgb, var(--accent) 12%, var(--surface));
    border: 1px solid var(--accent);
    border-radius: 12px;
    padding: 12px 14px;
  }
</style>
