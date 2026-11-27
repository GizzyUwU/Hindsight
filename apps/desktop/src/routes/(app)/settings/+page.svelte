<script lang="ts">
  import { onMount } from 'svelte';
  import {
    formatClock,
    getStartAtLogin,
    inTauri,
    loginCancel,
    loginOpen,
    loginStart,
    loginState,
    logout,
    setSettings,
    setStartAtLogin,
    snoozeByte,
    syncNow,
    type LoginState,
    type Settings
  } from '$lib/api';
  import { live, loadHistory, refresh } from '$lib/live.svelte';

  // The browser preview has no daemon: it acts out sign in and out with a sample account.
  // `?signed=out` starts it signed out.
  const preview = !inTauri();
  let previewSignedIn = $state(
    typeof location === 'undefined' || new URLSearchParams(location.search).get('signed') !== 'out'
  );

  const status = $derived(live.inApp ? live.status : null);
  /** The tracker answers; without it nothing here can change. */
  const reachable = $derived(preview || (live.loaded && !live.error && !!status));
  const signedIn = $derived(preview ? previewSignedIn : !!status?.logged_in);
  const username = $derived(preview ? 'orpheus' : (status?.username ?? null));
  const displayName = $derived(preview ? 'Orpheus' : (live.slack?.display_name ?? username));
  const picture = $derived(preview ? null : (live.slack?.image_url ?? null));
  let pictureFailed = $state(false);
  $effect(() => {
    void picture;
    pictureFailed = false;
  });

  // ---- sign in ----
  let login = $state<LoginState>({ state: 'idle' });
  let loginBusy = $state(false);
  let accountError = $state<string | null>(null);
  let pollId: ReturnType<typeof setInterval> | null = null;

  function stopPolling() {
    if (pollId) clearInterval(pollId);
    pollId = null;
  }

  function pollLogin() {
    stopPolling();
    pollId = setInterval(async () => {
      try {
        const next = await loginState();
        login = next;
        if (next.state === 'waiting') return;
        stopPolling();
        if (next.state === 'failed') accountError = next.error;
        await refresh();
      } catch {
        // the daemon restarting: try again on the next tick
      }
    }, 2000);
  }

  async function signIn() {
    loginBusy = true;
    accountError = null;
    if (preview) {
      login = { state: 'waiting', user_code: 'BCDF-2468', verification_uri: '', expires_at: new Date(Date.now() + 15 * 60_000).toISOString() };
      loginBusy = false;
      setTimeout(() => {
        if (login.state !== 'waiting') return;
        login = { state: 'idle' };
        previewSignedIn = true;
      }, 4000);
      return;
    }
    try {
      login = await loginStart();
      pollLogin();
    } catch (e) {
      accountError = String(e);
    } finally {
      loginBusy = false;
    }
  }

  async function cancelSignIn() {
    stopPolling();
    login = { state: 'idle' };
    if (!preview) await loginCancel().catch(() => {});
  }

  // ---- sign out ----
  let confirmingSignOut = $state(false);
  let signingOut = $state(false);

  async function signOut() {
    signingOut = true;
    accountError = null;
    try {
      if (preview) {
        await new Promise((r) => setTimeout(r, 700));
        previewSignedIn = false;
      } else {
        await logout();
        await refresh();
      }
      confirmingSignOut = false;
    } catch (e) {
      accountError = String(e);
    } finally {
      signingOut = false;
    }
  }

  // ---- sync now ----
  let syncing = $state(false);
  let syncNote = $state<{ text: string; error: boolean } | null>(null);

  async function runSync() {
    syncing = true;
    syncNote = null;
    try {
      if (preview) {
        await new Promise((r) => setTimeout(r, 600));
        syncNote = { text: 'Uploaded 12 events.', error: false };
      } else {
        const r = await syncNow();
        await refresh();
        syncNote = {
          text: r.uploaded_events === 0 ? 'Up to date.' : `Uploaded ${r.uploaded_events} ${r.uploaded_events === 1 ? 'event' : 'events'}.`,
          error: false
        };
      }
    } catch (e) {
      syncNote = { text: String(e), error: true };
    } finally {
      syncing = false;
    }
  }

  // ---- Byte ----
  let snoozing = $state<number | null>(null);
  const snoozedUntil = $derived.by(() => {
    const until = status?.snoozed_until ? new Date(status.snoozed_until) : null;
    return until && until.getTime() > Date.now() ? formatClock(until) : null;
  });

  async function snooze(minutes: number) {
    if (preview) return;
    snoozing = minutes;
    try {
      await snoozeByte(minutes);
      await refresh();
    } finally {
      snoozing = null;
    }
  }

  // ---- start at login ----
  /** Null when this build can't start at login (a development build). */
  let startAtLogin = $state<boolean | null>(null);
  let startAtLoginBusy = $state(false);
  let startAtLoginError = $state<string | null>(null);

  async function toggleStartAtLogin() {
    if (startAtLogin === null) return;
    const next = !startAtLogin;
    if (preview) {
      startAtLogin = next;
      return;
    }
    startAtLoginBusy = true;
    startAtLoginError = null;
    try {
      startAtLogin = await setStartAtLogin(next);
      if (startAtLogin !== next) startAtLoginError = 'Your system didn’t take the change.';
    } catch (e) {
      startAtLoginError = String(e);
    } finally {
      startAtLoginBusy = false;
    }
  }

  // ---- plan price and summaries ----
  const settings = $derived(
    live.history?.settings ?? { plan_monthly_usd: preview ? 20 : null, summaries: true, upload_pictures: true }
  );
  let planInput = $state('');
  let planTouched = $state(false);
  let savingSettings = $state(false);
  let settingsError = $state<string | null>(null);
  let planSaved = $state(false);
  const planShown = $derived(planTouched ? planInput : settings.plan_monthly_usd === null ? '' : String(settings.plan_monthly_usd));

  async function save(next: Settings) {
    if (preview) return;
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

  async function savePlan() {
    const raw = planInput.trim().replace(/^\$/, '');
    if (raw === '') return save({ ...settings, plan_monthly_usd: null });
    const v = Number(raw);
    if (!Number.isFinite(v) || v < 0 || v > 10000) {
      settingsError = 'Enter a monthly price in dollars, like 20.';
      return;
    }
    await save({ ...settings, plan_monthly_usd: v });
    if (!settingsError) {
      planSaved = true;
      setTimeout(() => (planSaved = false), 1600);
    }
  }

  onMount(() => {
    if (preview) {
      startAtLogin = true;
    } else {
      getStartAtLogin()
        .then((on) => (startAtLogin = on))
        .catch(() => (startAtLogin = null));
      // A sign in started earlier (another visit to this page) is picked up where it is.
      loginState()
        .then((s) => {
          login = s;
          if (s.state === 'waiting') pollLogin();
        })
        .catch(() => {});
    }
    return stopPolling;
  });
</script>

<svelte:head><title>Settings · Hindsight</title></svelte:head>

<header class="page-head">
  <h1 class="page-title">Settings</h1>
</header>

<div class="groups">
  <section class="group" aria-labelledby="account-h">
    <h2 id="account-h" class="group-title">Account</h2>

    <div class="row row--identity">
      <span class="avatar" aria-hidden="true">
        {#if signedIn && picture && !pictureFailed}
          <img src={picture} alt="" width="40" height="40" referrerpolicy="no-referrer" onerror={() => (pictureFailed = true)} />
        {:else if signedIn && displayName}
          {displayName.slice(0, 1).toUpperCase()}
        {:else}
          <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="10" cy="7.5" r="3.2" /><path d="M3.8 17c.9-3 3.3-4.6 6.2-4.6s5.3 1.6 6.2 4.6" stroke-linecap="round" /></svg>
        {/if}
      </span>
      <span class="who">
        {#if signedIn}
          {displayName ?? 'Signed in'}{#if username && username !== displayName}<span class="handle">@{username}</span>{/if}
        {:else}
          Not signed in
        {/if}
      </span>
      <div class="row-control">
        {#if signedIn}
          {#if !confirmingSignOut}
            <button class="btn" type="button" disabled={!reachable} onclick={() => (confirmingSignOut = true)}>Sign out</button>
          {/if}
        {:else if login.state !== 'waiting'}
          <button class="btn btn--primary" type="button" disabled={!reachable || loginBusy} onclick={signIn}>
            {loginBusy ? 'Opening…' : 'Sign in with Hack Club'}
          </button>
        {/if}
      </div>
    </div>

    {#if signedIn && confirmingSignOut}
      <div class="panel" role="group" aria-labelledby="signout-h">
        <p id="signout-h" class="panel-title">Sign out on this computer?</p>
        <div class="panel-actions">
          <button class="btn btn--danger" type="button" disabled={signingOut} onclick={signOut}>{signingOut ? 'Signing out…' : 'Sign out'}</button>
          <button class="btn" type="button" disabled={signingOut} onclick={() => (confirmingSignOut = false)}>Cancel</button>
        </div>
      </div>
    {/if}

    {#if !signedIn && login.state === 'waiting'}
      <div class="panel" role="group" aria-labelledby="code-h">
        <p id="code-h" class="panel-title">Approve this code in your browser</p>
        <p class="code mono" aria-label="Sign-in code {login.user_code.split('').join(' ')}">{login.user_code}</p>
        <p class="waiting" role="status"><span class="spinner" aria-hidden="true"></span>Waiting for approval</p>
        <div class="panel-actions">
          <button class="btn" type="button" onclick={() => (preview ? null : loginOpen())}>Open the page again</button>
          <button class="btn btn--quiet" type="button" onclick={cancelSignIn}>Cancel</button>
        </div>
      </div>
    {/if}

    {#if accountError}<p class="note note--error" role="alert">{accountError}</p>{/if}

    {#if signedIn}
      <div class="row">
        <span class="row-label">Sync</span>
        <div class="row-control">
          {#if syncNote}<span class="note" class:note--error={syncNote.error} role="status">{syncNote.text}</span>{/if}
          <button class="btn" type="button" disabled={!reachable || syncing} onclick={runSync}>
            {syncing ? 'Syncing…' : 'Sync now'}
          </button>
        </div>
      </div>
    {/if}
  </section>

  <section class="group" aria-labelledby="general-h">
    <h2 id="general-h" class="group-title">General</h2>

    <div class="row">
      <span class="row-label" id="snooze-label">
        Snooze Byte{#if snoozedUntil}<span class="handle">until {snoozedUntil}</span>{/if}
      </span>
      <div class="row-control">
        <div class="segmented" role="group" aria-labelledby="snooze-label">
          {#each [30, 60, 120] as m (m)}
            <button type="button" aria-pressed="false" onclick={() => snooze(m)} disabled={snoozing !== null || !reachable}>
              {snoozing === m ? '…' : m < 60 ? `${m} min` : `${m / 60} h`}
            </button>
          {/each}
        </div>
      </div>
    </div>

    <form class="row" onsubmit={(e) => { e.preventDefault(); void savePlan(); }}>
      <label class="row-label" for="plan">Claude plan, per month</label>
      <div class="row-control">
        <span class="plan-input">
          <span aria-hidden="true">$</span>
          <input
            id="plan"
            inputmode="decimal"
            placeholder="20"
            autocomplete="off"
            value={planShown}
            oninput={(e) => { planTouched = true; planSaved = false; planInput = e.currentTarget.value; }}
          />
        </span>
        <button class="btn" type="submit" disabled={savingSettings || !planTouched}>{planSaved ? 'Saved' : 'Save'}</button>
      </div>
    </form>

    <div class="row">
      <span class="row-label" id="summaries-label">Day summaries</span>
      <div class="row-control">
        <button
          type="button"
          role="switch"
          class="switch"
          aria-checked={settings.summaries}
          aria-labelledby="summaries-label"
          disabled={savingSettings}
          onclick={() => save({ ...settings, summaries: !settings.summaries })}
        ><span class="knob"></span></button>
      </div>
    </div>

    <div class="row">
      <span class="row-text">
        <span class="row-label" id="pictures-label">Upload snapshot pictures</span>
        <span class="row-hint" id="pictures-hint">
          Off, pictures stay on this computer and only proof of each one is sent. Verify a picture from Snapshots to show it later.
        </span>
      </span>
      <div class="row-control">
        <button
          type="button"
          role="switch"
          class="switch"
          aria-checked={settings.upload_pictures}
          aria-labelledby="pictures-label"
          aria-describedby="pictures-hint"
          disabled={savingSettings}
          onclick={() => save({ ...settings, upload_pictures: !settings.upload_pictures })}
        ><span class="knob"></span></button>
      </div>
    </div>

    {#if startAtLogin !== null}
      <div class="row">
        <span class="row-label" id="login-label">Start at login</span>
        <div class="row-control">
          <button
            type="button"
            role="switch"
            class="switch"
            aria-checked={startAtLogin}
            aria-labelledby="login-label"
            disabled={startAtLoginBusy}
            onclick={toggleStartAtLogin}
          ><span class="knob"></span></button>
        </div>
      </div>
    {/if}

    {#if settingsError}<p class="note note--error" role="alert">{settingsError}</p>{/if}
    {#if startAtLoginError}<p class="note note--error" role="alert">{startAtLoginError}</p>{/if}
  </section>
</div>

<style>
  .groups {
    display: flex;
    flex-direction: column;
    gap: var(--s-7);
    max-width: 720px;
    container-type: inline-size;
  }

  .group {
    display: flex;
    flex-direction: column;
  }

  .group-title {
    padding-bottom: 12px;
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s-3) var(--s-6);
    min-height: 72px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
    margin: 0;
  }

  .row-label {
    font-size: 15px;
    font-weight: 500;
    color: var(--ink);
  }

  .row-text {
    display: grid;
    gap: 4px;
  }

  .row-hint {
    max-width: 52ch;
    font-size: 13px;
    line-height: 1.45;
    color: var(--muted);
  }

  .handle {
    margin-left: 8px;
    font-size: 14px;
    font-weight: 400;
    color: var(--muted);
  }

  .row-control {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--s-3);
  }

  @container (max-width: 520px) {
    .row {
      grid-template-columns: minmax(0, 1fr);
    }

    .row-control {
      justify-content: flex-start;
      flex-wrap: wrap;
    }

    .row--identity {
      grid-template-columns: 40px minmax(0, 1fr);
    }

    .row--identity .row-control {
      grid-column: 1 / -1;
    }
  }

  /* ---- account ---- */

  .row--identity {
    grid-template-columns: 40px minmax(0, 1fr) auto;
    gap: var(--s-3) var(--s-4);
  }

  .avatar {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: var(--ink);
    color: var(--bg);
    font-size: 16px;
    font-weight: 600;
  }

  .avatar img {
    width: 100%;
    height: 100%;
    border-radius: 50%;
    object-fit: cover;
  }

  .avatar svg {
    width: 22px;
    height: 22px;
  }

  .who {
    font-size: 16px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  /* A step inside the account: confirming sign out, or the sign-in code. */
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    margin-bottom: 14px;
    padding: var(--s-5);
    border-radius: var(--r-card);
    background: var(--surface);
    animation: panel-in var(--m-in) var(--ease-enter);
  }

  @keyframes panel-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }

  .panel-title {
    font-size: 16px;
    font-weight: 600;
  }

  .panel-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-2);
    margin-top: 4px;
  }

  .code {
    font-size: 32px;
    font-weight: 500;
    letter-spacing: 0.12em;
    line-height: 1.2;
  }

  .waiting {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
  }

  .spinner {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid var(--faint);
    border-top-color: var(--accent);
    animation: spin 900ms linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .btn--danger {
    border-color: transparent;
    background: var(--off);
    color: #fff;
    font-weight: 600;
  }

  .btn--quiet {
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }

  @media (hover: hover) and (pointer: fine) {
    .btn--danger:hover:not(:disabled) {
      border-color: transparent;
      color: #fff;
      background: color-mix(in srgb, var(--off) 86%, black);
    }

    .btn--quiet:hover:not(:disabled) {
      border-color: transparent;
      background: var(--raised);
    }
  }

  .note {
    font-size: 14px;
    color: var(--muted);
  }

  p.note {
    margin: 0 0 14px;
  }

  .note--error {
    color: var(--off);
  }

  /* ---- controls ---- */

  .plan-input {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 120px;
    min-height: 44px;
    padding: 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-control);
    background: var(--raised);
    font-family: var(--mono);
    color: var(--muted);
    transition: border-color var(--m-out) var(--ease);
  }

  .plan-input input {
    width: 100%;
    min-width: 0;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--ink);
    font: inherit;
  }

  .plan-input:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-tint);
  }

  /* A switch: on is the accent, the knob slides. */
  .switch {
    position: relative;
    flex-shrink: 0;
    width: 44px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: 999px;
    background: var(--faint);
    transition: background-color var(--m-in) var(--ease);
  }

  .switch[aria-checked='true'] {
    background: var(--accent);
  }

  .switch .knob {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.2);
    transition:
      transform var(--m-in) var(--ease),
      width var(--m-in) var(--ease);
  }

  .switch[aria-checked='true'] .knob {
    transform: translateX(18px);
  }

  .switch:active:not(:disabled) .knob {
    width: 24px;
  }

  .switch[aria-checked='true']:active:not(:disabled) .knob {
    transform: translateX(14px);
  }

  .switch:disabled {
    cursor: default;
    opacity: 0.6;
  }

  /* An invisible 44px hit area around the 26px track. */
  .switch::after {
    content: '';
    position: absolute;
    inset: -9px -4px;
  }

  @media (prefers-reduced-motion: reduce) {
    .panel {
      animation: none;
    }
  }
</style>
