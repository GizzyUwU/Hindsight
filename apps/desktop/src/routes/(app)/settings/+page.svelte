<script lang="ts">
  import { onMount } from 'svelte';
  import { ago, daemonInfo, formatDuration, getConnections, setSettings, snoozeByte, type Connection } from '$lib/api';
  import { live, loadHistory, refresh } from '$lib/live.svelte';
  import * as mock from '$lib/mock';

  const status = $derived(live.inApp ? live.status : null);
  const windowS = $derived(status?.attention_window_s ?? 35);
  const windowLabel = $derived(windowS < 120 ? `${windowS} s` : `${Math.round(windowS / 60)} min`);
  const confirmS = $derived(status?.confirm_window_s || 20);
  const snoozedUntil = $derived.by(() => {
    const until = status?.snoozed_until ? new Date(status.snoozed_until) : null;
    return until && until.getTime() > Date.now()
      ? until.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
      : null;
  });

  let snoozing = $state<number | null>(null);

  // ---- connections ----
  let connections = $state<Connection[] | null>(null);
  /** How to run the daemon in a terminal (the installed one isn't on PATH). */
  let daemonCommand = $state('hindsight-daemon');
  onMount(() => {
    if (!live.inApp) {
      connections = mock.connections.map((c) => ({ id: c.name, ...c, last_seen: null }));
      return;
    }
    getConnections()
      .then((c) => (connections = c))
      .catch(() => (connections = []));
    daemonInfo()
      .then((i) => (daemonCommand = i.command))
      .catch(() => {});
  });

  // ---- plan price and summaries ----
  const settings = $derived(live.history?.settings ?? { plan_monthly_usd: live.inApp ? null : 20, summaries: true });
  let planInput = $state('');
  let planTouched = $state(false);
  let savingSettings = $state(false);
  let settingsError = $state<string | null>(null);
  const planShown = $derived(planTouched ? planInput : settings.plan_monthly_usd === null ? '' : String(settings.plan_monthly_usd));

  async function save(next: { plan_monthly_usd: number | null; summaries: boolean }) {
    if (!live.inApp) return;
    savingSettings = true;
    settingsError = null;
    try {
      await setSettings(next);
      await loadHistory();
      planTouched = false;
    } catch (e) {
      settingsError = String(e);
    } finally {
      savingSettings = false;
    }
  }

  function savePlan() {
    const raw = planInput.trim().replace(/^\$/, '');
    if (raw === '') return save({ ...settings, plan_monthly_usd: null });
    const v = Number(raw);
    if (!Number.isFinite(v) || v < 0 || v > 10000) {
      settingsError = 'Enter a monthly price in dollars, like 20';
      return;
    }
    return save({ ...settings, plan_monthly_usd: v });
  }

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
    ['Watching the agent, if you react within 20s', '100%'],
    ['Hand coding', '100%'],
    ['Answering Byte', '100%'],
    ['Dev research, allowlisted', '100%, capped'],
    ['Unattended, you’re away', '0%']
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
    <span class="figure">{windowLabel}</span>
    <p class="hint">
      Set by the server, so everyone is counted the same way. Watching only counts if you react within
      {confirmS} s after it.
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
    </div>
    {#if connections === null}
      <p class="card-sub">Checking…</p>
    {:else if connections.length === 0}
      <p class="card-sub">Couldn’t ask the daemon what’s connected.</p>
    {:else}
      <ul class="conns">
        {#each connections as c (c.id)}
          <li>
            <span class="dot" class:dot--on={c.connected} aria-hidden="true"></span>
            <span class="conn-name">{c.name}<span class="card-sub">{c.detail}</span></span>
            <span class="conn-state">{c.connected ? (ago(c.last_seen) ?? 'Connected') : 'Not set up'}</span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section class="card" aria-labelledby="cost-title">
    <h2 id="cost-title" class="card-title card-title--sm">Cost and summaries</h2>
    <form class="plan" onsubmit={(e) => { e.preventDefault(); void savePlan(); }}>
      <label for="plan">Your Claude plan, per month</label>
      <span class="plan-row">
        <span class="plan-input">
          <span aria-hidden="true">$</span>
          <input
            id="plan"
            inputmode="decimal"
            placeholder="20"
            value={planShown}
            oninput={(e) => { planTouched = true; planInput = e.currentTarget.value; }}
          />
        </span>
        <button class="btn" type="submit" disabled={savingSettings || !planTouched}>Save</button>
      </span>
      <span class="hint">Used for “What you paid” on Home. Leave it empty if you pay per token.</span>
    </form>
    <label class="toggle">
      <input
        type="checkbox"
        checked={settings.summaries}
        disabled={savingSettings}
        onchange={(e) => save({ ...settings, summaries: e.currentTarget.checked })}
      />
      <span>
        Day summaries
        <span class="card-sub">Your own Claude Code writes one line about each finished day from your notes and numbers.</span>
      </span>
    </label>
    {#if settingsError}<p class="hint error">{settingsError}</p>{/if}
  </section>

  <section class="card" aria-labelledby="account-title">
    <h2 id="account-title" class="card-title card-title--sm">Account and sync</h2>
    <dl class="kv">
      <div><dt>Hack Club account</dt><dd>{status ? (status.logged_in ? (status.username ?? 'Signed in') : 'Not signed in') : live.inApp ? '—' : 'orpheus'}</dd></div>
      <div><dt>Waiting to sync</dt><dd class="mono">{status?.pending_events ?? 0} events</dd></div>
      <div><dt>Events logged</dt><dd class="mono">{status?.event_count ?? (live.inApp ? '—' : 1284)}</dd></div>
      <div><dt>Daemon up for</dt><dd class="mono">{status ? formatDuration(status.uptime_s) : live.inApp ? '—' : formatDuration(15120)}</dd></div>
    </dl>
    {#if status && !status.logged_in}
      <p class="hint">Sign in with <code>{daemonCommand} login</code> in a terminal so your time syncs to the server.</p>
    {/if}
  </section>

  <section class="card" aria-labelledby="privacy-title">
    <h2 id="privacy-title" class="card-title card-title--sm">Privacy</h2>
    <dl class="kv stacked">
      <div><dt>Never recorded</dt><dd>Prompt text, code, diffs, file paths, commit messages, screen contents</dd></div>
      <div><dt>Synced</dt><dd>Event times and kinds, lengths and keyed hashes, token counts, branch and commit hash on commits and snapshots, your notes and answers to Byte</dd></div>
      <div><dt>Only on this computer</dt><dd>Repo locations, keyed hashes of lines the agent wrote (to measure what you kept) and of lines you typed (to tell which committed lines are yours), day summaries</dd></div>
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

  .plan {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .plan label {
    font-size: 14px;
    font-weight: 500;
  }

  .plan-row {
    display: flex;
    gap: 8px;
  }

  .plan-input {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: 1;
    max-width: 160px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    font-family: var(--mono, ui-monospace, monospace);
  }

  .plan-input input {
    width: 100%;
    min-height: 34px;
    border: 0;
    outline: 0;
    background: transparent;
    color: inherit;
    font: inherit;
  }

  .plan-input:focus-within {
    border-color: var(--accent);
  }

  .toggle {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    font-size: 14px;
    font-weight: 500;
    cursor: pointer;
  }

  .toggle input {
    margin-top: 3px;
    accent-color: var(--accent);
  }

  .toggle .card-sub {
    display: block;
    font-weight: 400;
  }

  .error {
    color: var(--danger, #c0392b);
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
