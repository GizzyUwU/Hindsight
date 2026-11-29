<script lang="ts">
  // The dashboard's own title bar: the native frame is off (tauri.conf.json), so this strip
  // drags the window and carries minimise / maximise / close. On macOS the native traffic
  // lights stay (overlay title bar, set up in lib.rs), so only the drag strip is drawn.
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';

  const mac = typeof navigator !== 'undefined' && /Mac/i.test(navigator.userAgent);
  const win = getCurrentWindow();
  // Bound by the layout, which rounds the window's corners only when it isn't maximized.
  // `overlay` (setup): the strip floats over the page, see-through and with no sidebar
  // divider, so the page's own colours run up to the window's top edge.
  let { maximized = $bindable(false), overlay = false }: { maximized?: boolean; overlay?: boolean } = $props();

  onMount(() => {
    const sync = async () => {
      maximized = await win.isMaximized();
    };
    void sync();
    const unlisten = win.onResized(() => void sync());
    return () => void unlisten.then((off) => off());
  });
</script>

<header class="bar" class:mac class:overlay data-tauri-drag-region>
  {#if !overlay}<div class="side" data-tauri-drag-region></div>{/if}
  <div class="fill" data-tauri-drag-region></div>

  {#if !mac}
    <div class="controls">
      <button type="button" class="ctl" aria-label="Minimise" onclick={() => win.minimize()}>
        <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" /></svg>
      </button>
      <button
        type="button"
        class="ctl"
        aria-label={maximized ? 'Restore' : 'Maximise'}
        onclick={() => win.toggleMaximize()}
      >
        {#if maximized}
          <svg viewBox="0 0 10 10" aria-hidden="true">
            <rect x="0.5" y="2.5" width="7" height="7" rx="1" />
            <path d="M2.5 2.5V1.5a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-1" />
          </svg>
        {:else}
          <svg viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" rx="1.5" /></svg>
        {/if}
      </button>
      <button type="button" class="ctl ctl--close" aria-label="Close" onclick={() => win.close()}>
        <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0.5 0.5l9 9M9.5 0.5l-9 9" /></svg>
      </button>
    </div>
  {/if}
</header>

<style>
  .bar {
    height: var(--titlebar-h);
    flex-shrink: 0;
    display: flex;
    align-items: stretch;
    background: var(--bg);
    user-select: none;
    -webkit-user-select: none;
  }

  .bar.overlay {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    z-index: 10;
    background: transparent;
  }

  /* Continues the sidebar's divider up through the bar. */
  .side {
    width: 240px;
    flex-shrink: 0;
    border-right: 1px solid var(--line);
  }

  .fill {
    flex: 1;
    min-width: 0;
  }

  .controls {
    display: flex;
  }

  .ctl {
    width: 46px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--muted);
    transition:
      background-color var(--m-out) var(--ease),
      color var(--m-out) var(--ease);
  }

  .ctl svg {
    width: 10px;
    height: 10px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.1;
    overflow: visible;
  }

  .ctl:focus-visible {
    outline-offset: -2px;
  }

  @media (hover: hover) and (pointer: fine) {
    .ctl:hover {
      background: var(--surface);
      color: var(--ink);
    }

    .ctl--close:hover {
      background: var(--off);
      color: #ffffff;
    }
  }

  .ctl:active {
    background: var(--line);
    transition-duration: var(--m-press);
  }

  .ctl--close:active {
    background: color-mix(in srgb, var(--off) 85%, #000);
    color: #ffffff;
  }

  @media (max-width: 860px) {
    .side {
      display: none;
    }
  }
</style>
