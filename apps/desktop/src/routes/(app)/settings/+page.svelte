<script lang="ts">
  import { formatDuration, snoozeByte } from '$lib/api';
  import { live, refresh } from '$lib/live.svelte';
  import * as mock from '$lib/mock';

  const status = $derived(live.inApp ? live.status : null);
  const windowMin = $derived(Math.round((status?.attention_window_s ?? 300) / 60));
  const snoozedUntil = $derived.by(() => {
    const until = status?.snoozed_until ? new Date(status.snoozed_until) : null;
    return until && until.getTime() > Date.now()
      ? until.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
      : null;
  });

  let snoozing = $state<number | null>(null);

  async function snooze(minutes: number) {
    if (!live.inApp) return;
    snoozing = minutes;
    try {
      await snoozeByte(minutes);
      await refresh();
    } finally {
      snoozing = null;
    }
  }

  const credit = [
    ['Writing prompts', '100%'],
    ['Reviewing agent output', '100%'],
    ['Hand coding', '100%'],
    ['Answering Byte', '100%'],
    ['Dev research, allowlisted', '100%, capped'],
    ['Agent alone, you’re away', '0%']
  ];
</script>

<svelte:head><title>Settings · Hindsight</title></svelte:head>

<header class="page-head">
  <div>
    <span class="eyebrow">{status ? `Daemon ${status.version}` : 'This computer'}</span>
    <h1 class="page-title">Settings</h1>
  </div>
</header>

<div class="grid">
  <section class="card" aria-labelledby="window-title">
    <div>
      <h2 id="window-title" class="card-title card-title--sm">Attention window</h2>
      <p class="card-sub">How long agent time keeps counting after your last prompt, keystroke or answer.</p>
    </div>
    <span class="figure">{windowMin} min</span>
    <p class="hint">
      Set it with <code>HINDSIGHT_ATTENTION_SECONDS</code> before starting the daemon. Anything from 5 to 10
      minutes is fair.
    </p>
  </section>

  <section class="card" aria-labelledby="byte-title">
    <div>
      <h2 id="byte-title" class="card-title card-title--sm">Byte</h2>
      <p class="card-sub">
        {snoozedUntil ? `Quiet until ${snoozedUntil}.` : 'Asks at most once every 15 minutes while an agent runs.'}
      </p>
    </div>
    <div class="snooze">
      <span class="label">Snooze for</span>
      <div class="segmented" role="group" aria-label="Snooze Byte">
        {#each [30, 60, 120] as m (m)}
          <button type="button" aria-pressed="false" onclick={() => snooze(m)} disabled={snoozing !== null}>
            {snoozing === m ? '…' : m < 60 ? `${m} min` : `${m / 60} h`}
          </button>
        {/each}
      </div>
    </div>
    <dl class="kv">
      <div><dt>Asks when</dt><dd>A run passes 2 min with no input</dd></div>
      <div><dt>Also when</dt><dd>A big diff lands, or you’re about to commit</dd></div>
    </dl>
  </section>

  <section class="card" aria-labelledby="conn-title">
    <div class="card-head">
      <h2 id="conn-title" class="card-title card-title--sm">Connections</h2>
      {#if live.inApp}<span class="sample">Sample</span>{/if}
    </div>
    <ul class="conns">
      {#each mock.connections as c (c.name)}
        <li>
          <span class="dot" class:dot--on={c.connected} aria-hidden="true"></span>
          <span class="conn-name">{c.name}<span class="card-sub">{c.detail}</span></span>
          <span class="conn-state">{c.connected ? 'Connected' : 'Not installed'}</span>
        </li>
      {/each}
    </ul>
  </section>

  <section class="card" aria-labelledby="account-title">
    <h2 id="account-title" class="card-title card-title--sm">Account and sync</h2>
    <dl class="kv">
      <div><dt>Hack Club account</dt><dd>{status ? (status.logged_in ? (status.username ?? 'Signed in') : 'Not signed in') : 'orpheus'}</dd></div>
      <div><dt>Waiting to sync</dt><dd class="mono">{status?.pending_events ?? 0} events</dd></div>
      <div><dt>Events logged</dt><dd class="mono">{status?.event_count ?? 1284}</dd></div>
      <div><dt>Daemon up for</dt><dd class="mono">{formatDuration(status?.uptime_s ?? 15120)}</dd></div>
    </dl>
    {#if status && !status.logged_in}
      <p class="hint">Sign in with <code>hindsight-daemon login</code> so your time syncs to the server.</p>
    {/if}
  </section>

  <section class="card" aria-labelledby="privacy-title">
    <h2 id="privacy-title" class="card-title card-title--sm">Privacy</h2>
    <dl class="kv stacked">
      <div><dt>Logged here</dt><dd>Everything: notes, prompts, transcripts, snapshots, research domains</dd></div>
      <div><dt>Synced automatically</dt><dd>Time and token totals, transcript hashes, commit hashes</dd></div>
    </dl>
  </section>

  <section class="card" aria-labelledby="credit-title">
    <h2 id="credit-title" class="card-title card-title--sm">What counts</h2>
    <dl class="kv">
      {#each credit as [what, share] (what)}
        <div><dt>{what}</dt><dd class="mono" class:zero={share === '0%'}>{share}</dd></div>
      {/each}
    </dl>
  </section>
</div>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(340px, 1fr));
    gap: var(--s-4);
    align-items: start;
  }

  .card-sub {
    display: block;
    margin-top: 4px;
    font-size: 14px;
  }

  .figure {
    font-size: 36px;
    line-height: 1.1;
    font-weight: 500;
    letter-spacing: -0.035em;
  }

  .hint {
    font-size: 13px;
    color: var(--muted);
  }

  code {
    font-family: var(--mono);
    font-size: 12px;
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--raised);
    color: var(--ink);
  }

  .snooze {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
  }

  .snooze .label {
    font-size: 14px;
  }

  .snooze .segmented {
    background: var(--raised);
  }

  .kv dt {
    color: var(--ink);
  }

  .kv dd {
    color: var(--muted);
  }

  .stacked > div {
    flex-direction: column;
    gap: 2px;
  }

  .stacked dd {
    text-align: left;
  }

  .zero {
    color: var(--ink) !important;
    font-weight: 600;
  }

  .conns {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .conns li {
    display: grid;
    grid-template-columns: 8px minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
    padding: 10px 0;
    border-top: 1px solid var(--line);
    font-size: 14px;
  }

  .conns li:last-child {
    border-bottom: 1px solid var(--line);
  }

  .conn-name {
    font-weight: 500;
  }

  .conn-name .card-sub {
    margin-top: 0;
    font-size: 13px;
    font-weight: 400;
  }

  .conn-state {
    font-size: 13px;
    color: var(--muted);
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    border: 1.5px solid var(--muted);
  }

  .dot--on {
    border: 0;
    background: var(--ok);
  }
</style>
