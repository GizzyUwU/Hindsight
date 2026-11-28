<script lang="ts">
  import { setProfile, setSettings, type Settings } from '$lib/api';
  import { live, loadHistory } from '$lib/live.svelte';
  import { keepProfile, preview, profile, reachable, signedIn, wait } from './account.svelte';

  const p = $derived(profile());
  const isIn = $derived(signedIn());
  const canAct = $derived(reachable());

  // ---- public profile ----
  let publicBusy = $state(false);
  let publicError = $state<string | null>(null);

  async function togglePublic() {
    if (!p) return;
    const next = !p.public_profile;
    publicBusy = true;
    publicError = null;
    try {
      if (preview) {
        await wait(300);
        keepProfile({ ...p, public_profile: next });
      } else {
        keepProfile(await setProfile({ public_profile: next }));
      }
    } catch (e) {
      publicError = String(e);
    } finally {
      publicBusy = false;
    }
  }

  // ---- snapshot pictures ----
  let previewSettings = $state<Settings>({ plan_monthly_usd: 20, summaries: true, upload_pictures: true });
  const settings = $derived(
    preview ? previewSettings : (live.history?.settings ?? { plan_monthly_usd: null, summaries: true, upload_pictures: true })
  );
  let picturesBusy = $state(false);
  let picturesError = $state<string | null>(null);

  async function togglePictures() {
    const next = { ...settings, upload_pictures: !settings.upload_pictures };
    if (preview) {
      previewSettings = next;
      return;
    }
    picturesBusy = true;
    picturesError = null;
    try {
      await setSettings(next);
      await loadHistory();
    } catch (e) {
      picturesError = String(e);
    } finally {
      picturesBusy = false;
    }
  }
</script>

<div class="st-stack">
  <section class="st-card" aria-labelledby="share-h">
    <div class="st-card-head">
      <h2 id="share-h" class="st-card-title">Who sees what</h2>
      <p class="st-card-sub">Your dashboard is always yours alone. These choose what leaves it.</p>
    </div>

    {#if isIn}
      <div class="st-row">
        <div class="st-row-text">
          <span class="st-label" id="public-label">Public stats</span>
          <span class="st-hint" id="public-hint">
            Anyone can look up your hours and what you’re working on now by your username{#if p}, <span class="mono">@{p.username}</span>{/if}: for leaderboards and stat badges. Off, only you see them.
          </span>
        </div>
        <div class="st-control">
          <button type="button" role="switch" class="st-switch" aria-checked={p?.public_profile ?? false} aria-labelledby="public-label" aria-describedby="public-hint"
            disabled={!p || publicBusy || !canAct} onclick={togglePublic}><span class="knob"></span></button>
        </div>
      </div>
      {#if publicError}<p class="st-status st-status--error" role="alert">{publicError}</p>{/if}
    {/if}

    <div class="st-row">
      <div class="st-row-text">
        <span class="st-label" id="pictures-label">Upload snapshot pictures</span>
        <span class="st-hint" id="pictures-hint">
          Off, pictures stay on this computer and only proof of each one is sent. Verify a picture from Snapshots to show it later.
        </span>
      </div>
      <div class="st-control">
        <button type="button" role="switch" class="st-switch" aria-checked={settings.upload_pictures} aria-labelledby="pictures-label" aria-describedby="pictures-hint"
          disabled={picturesBusy} onclick={togglePictures}><span class="knob"></span></button>
      </div>
    </div>
    {#if picturesError}<p class="st-status st-status--error" role="alert">{picturesError}</p>{/if}
  </section>
</div>
