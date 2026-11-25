<script lang="ts">
  import { onMount } from 'svelte';
  import { afterNavigate } from '$app/navigation';
  import { page } from '$app/state';
  import { live, startPolling } from '$lib/live.svelte';
  import { inTauri } from '$lib/api';
  import TitleBar from '$lib/components/TitleBar.svelte';

  let { children } = $props();

  const nav = [
    { href: '/', label: 'Home' },
    { href: '/today', label: 'Today' },
    { href: '/projects', label: 'Projects' },
    { href: '/recaps', label: 'Recaps' },
    { href: '/snapshots', label: 'Snapshots' }
  ];

  const running = $derived(live.loaded && !live.error);
  // Browser preview shows a sample profile; the app shows who this computer is signed in as.
  const name = $derived(
    live.inApp ? (live.slack?.display_name ?? live.status?.username ?? null) : 'orpheus'
  );
  const picture = $derived(live.inApp ? (live.slack?.image_url ?? null) : null);
  let pictureFailed = $state(false);
  $effect(() => {
    void picture;
    pictureFailed = false; // a new picture gets a fresh try
  });
  const signedIn = $derived(live.inApp ? !!live.status?.logged_in : true);
  // Only a problem earns a line under the name; when all is well the name stands alone.
  const subline = $derived(
    !live.loaded ? null : !running ? 'Tracker not running' : signedIn ? null : 'Not signed in'
  );
  const onSettings = $derived(page.url.pathname === '/settings');
  // The app window has no native frame, so it draws its own title bar.
  const framed = inTauri();
  // Linux leaves a frameless window's corners square, so the window there is transparent
  // (lib.rs) and the frame rounds itself, except when maximized.
  const rounded = framed && /Linux/i.test(navigator.userAgent);
  let maximized = $state(false);

  // A section's own pages (a project under Projects) keep its nav item current.
  const current = (href: string) =>
    page.url.pathname === href || (href !== '/' && page.url.pathname.startsWith(`${href}/`));

  // The shell scrolls, not the window, so a new page starts at its top by hand.
  let shell = $state<HTMLDivElement>();
  afterNavigate(({ type }) => {
    if (type !== 'popstate' && type !== 'enter') shell?.scrollTo({ top: 0 });
  });

  onMount(() => {
    if (rounded) document.documentElement.classList.add('transparent-window');
    return startPolling();
  });
</script>

<div class="frame" class:framed class:rounded={rounded && !maximized}>
{#if framed}
  <TitleBar bind:maximized />
{/if}
<div class="shell" bind:this={shell}>
  <aside class="side-col">
  <div class="side">
    <a class="brand" href="/">
      <img src="/byte/byte-wave.png" alt="" width="38" height="36" draggable="false" />
      <span>Hindsight</span>
    </a>

    <nav aria-label="Main">
      {#each nav as item (item.href)}
        <a href={item.href} aria-current={current(item.href) ? 'page' : undefined}>
          {item.label}
        </a>
      {/each}
    </nav>

    <div class="profile">
      <span class="avatar" aria-hidden="true">
        {#if picture && !pictureFailed}
          <img src={picture} alt="" width="36" height="36" referrerpolicy="no-referrer" onerror={() => (pictureFailed = true)} />
        {:else if name}
          {name.slice(0, 1).toUpperCase()}
        {:else}
          <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="10" cy="7.5" r="3.2" /><path d="M3.8 17c.9-3 3.3-4.6 6.2-4.6s5.3 1.6 6.2 4.6" stroke-linecap="round" /></svg>
        {/if}
      </span>
      <span class="who">
        <span class="name">{name ?? (signedIn ? 'Signed in' : 'Not signed in')}</span>
        {#if subline}
          <span class="sub" role="status">
            <span class="dot" class:dot--off={!running} class:dot--idle={running && !signedIn}></span>
            {subline}
          </span>
        {/if}
      </span>
      <a class="icon-btn gear" href="/settings" aria-label="Settings" aria-current={onSettings ? 'page' : undefined}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915" /><circle cx="12" cy="12" r="3" /></svg>
      </a>
    </div>
  </div>
  </aside>

  <main class="main">
    <div class="content">
      {@render children()}
    </div>
  </main>
</div>
</div>

<style>
  .frame {
    --titlebar-h: 0px;
    height: 100vh;
    display: flex;
    flex-direction: column;
  }

  .frame.framed {
    --titlebar-h: 40px;
  }

  .frame.rounded {
    position: relative;
    overflow: hidden;
    border-radius: var(--r-window);
    background: var(--bg);
  }

  /* A hairline edge, so the window doesn't melt into a light desktop. */
  .frame.rounded::after {
    content: '';
    position: absolute;
    inset: 0;
    z-index: 1000;
    border: 1px solid var(--line-strong);
    border-radius: inherit;
    pointer-events: none;
  }

  /* The shell scrolls, not the page, so the scrollbar starts below the title bar. */
  .shell {
    /* Contains absolutely positioned descendants (e.g. .visually-hidden labels); without it
       they resolve against the page and stretch it, giving the page a second scrollbar. */
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr);
  }

  /* ---- sidebar ---- */

  .side-col {
    border-right: 1px solid var(--line);
  }

  .side {
    position: sticky;
    top: 0;
    height: calc(100vh - var(--titlebar-h));
    padding: 28px 20px;
    display: flex;
    flex-direction: column;
    gap: 28px;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 8px;
    color: var(--ink);
    text-decoration: none;
  }

  .brand img {
    width: 38px;
    height: auto;
  }

  .brand span {
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.03em;
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  nav a {
    display: flex;
    align-items: center;
    min-height: 44px;
    padding: 0 12px;
    border-radius: var(--r-control);
    font-size: 15px;
    color: var(--muted);
    text-decoration: none;
    transition:
      background-color var(--m-out) var(--ease),
      color var(--m-out) var(--ease);
  }

  nav a[aria-current='page'] {
    background: var(--surface);
    color: var(--ink);
    font-weight: 600;
  }

  @media (hover: hover) and (pointer: fine) {
    nav a:not([aria-current='page']):hover {
      color: var(--ink);
      background: color-mix(in srgb, var(--surface) 55%, transparent);
    }
  }

  .profile {
    margin-top: auto;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 10px 10px 12px;
    border-radius: 14px;
    background: var(--surface);
  }

  .avatar {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    flex-shrink: 0;
    border-radius: 50%;
    background: var(--ink);
    color: var(--bg);
    font-size: 15px;
    font-weight: 600;
  }

  .avatar img {
    width: 100%;
    height: 100%;
    border-radius: 50%;
    object-fit: cover;
  }

  .avatar svg {
    width: 20px;
    height: 20px;
  }

  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .name {
    font-size: 14px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sub {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--muted);
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
    flex-shrink: 0;
  }

  .dot--idle {
    background: var(--faint);
  }

  .dot--off {
    background: var(--off);
  }

  .gear {
    width: 36px;
    height: 36px;
    flex-shrink: 0;
  }

  .gear svg {
    width: 20px;
    height: 20px;
  }

  .gear[aria-current='page'] {
    background: var(--raised);
    color: var(--ink);
  }

  /* ---- content ---- */

  .main {
    min-width: 0;
    padding: 32px 40px 48px;
  }

  /* Under the title bar the strip itself gives the top breathing room. */
  @media (min-width: 861px) {
    .framed .side,
    .framed .main {
      padding-top: 12px;
    }
  }

  @media (max-width: 860px) {
    .framed .side {
      padding-top: 4px;
    }
  }

  .content {
    max-width: 1120px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: var(--s-5);
  }

  /* Narrow windows: the sidebar becomes a top bar with a scrolling tab row. */
  @media (max-width: 860px) {
    .shell {
      grid-template-columns: minmax(0, 1fr);
    }

    .side-col {
      border-right: 0;
      border-bottom: 1px solid var(--line);
    }

    .side {
      position: static;
      height: auto;
      padding: 16px 16px 0;
      gap: 12px;
    }

    .brand {
      padding: 0;
    }

    nav {
      flex-direction: row;
      gap: 4px;
      margin: 0 -16px;
      padding: 0 16px 12px;
      overflow-x: auto;
      scrollbar-width: none;
    }

    nav a {
      flex-shrink: 0;
      min-height: 40px;
    }

    .side {
      position: relative;
    }

    .profile {
      position: absolute;
      top: 12px;
      right: 16px;
      margin: 0;
      padding: 4px;
      gap: 4px;
    }

    .who {
      display: none;
    }

    .avatar {
      width: 32px;
      height: 32px;
      font-size: 14px;
    }

    .main {
      padding: 24px 24px 40px;
    }
  }

  @media (max-width: 640px) {
    .main {
      padding: 20px 16px 32px;
    }
  }
</style>
