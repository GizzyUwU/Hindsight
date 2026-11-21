<script lang="ts">
  import { onMount } from 'svelte';
  import {
    byteDismiss,
    byteSkip,
    byteSubmit,
    getBytePrompt,
    inTauri,
    onBytePrompt,
    type BytePrompt
  } from '$lib/api';

  // Demo prompt so the UI is usable in a plain browser tab (`npm run dev`).
  const demo: BytePrompt = {
    mode: 'question',
    id: null,
    text: 'What is the agent working on right now?',
    mood: 'nerd',
    project: 'hindsight'
  };

  let prompt = $state<BytePrompt | null>(null);
  let answer = $state('');
  let busy = $state(false);
  let field = $state<HTMLTextAreaElement>();
  let dismissTimer: ReturnType<typeof setTimeout> | undefined;

  function show(p: BytePrompt) {
    clearTimeout(dismissTimer);
    prompt = p;
    answer = '';
    busy = false;
    if (p.mode === 'info') {
      dismissTimer = setTimeout(() => void dismiss(), 2500);
    } else {
      queueMicrotask(() => field?.focus());
    }
  }

  /** After a command, show whatever Rust says is current (e.g. an error notice), else clear. */
  async function settle() {
    const next = inTauri() ? await getBytePrompt().catch(() => null) : null;
    if (next) show(next);
    else prompt = null;
  }

  async function send() {
    const text = answer.trim();
    if (!text || busy) return;
    busy = true;
    try {
      if (inTauri()) await byteSubmit(text);
    } finally {
      await settle();
    }
  }

  async function skip() {
    if (busy) return;
    busy = true;
    try {
      if (inTauri()) await byteSkip();
    } finally {
      await settle();
    }
  }

  async function dismiss() {
    clearTimeout(dismissTimer);
    if (inTauri()) await byteDismiss();
    prompt = null;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void send();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      void (prompt?.mode === 'info' ? dismiss() : skip());
    }
  }

  onMount(() => {
    // The window is transparent; the page must not paint a background of its own.
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';

    let unlisten: (() => void) | undefined;
    if (inTauri()) {
      void getBytePrompt().then((p) => p && show(p));
      void onBytePrompt(show).then((u) => (unlisten = u));
    } else {
      show(demo);
    }
    return () => {
      unlisten?.();
      clearTimeout(dismissTimer);
    };
  });
</script>

<main>
  {#if prompt}
    <section class="card" aria-live="polite">
      <div class="head" data-tauri-drag-region>
        <img
          class="byte"
          src={`/byte/byte-${prompt.mood}.png`}
          alt=""
          width="64"
          height="64"
          draggable="false"
          data-tauri-drag-region
        />
        <div class="bubble" data-tauri-drag-region>
          {#if prompt.project}<span class="project">{prompt.project}</span>{/if}
          <p id="byte-question">{prompt.text}</p>
        </div>
      </div>

      {#if prompt.mode !== 'info'}
        <textarea
          bind:this={field}
          bind:value={answer}
          onkeydown={onKey}
          rows="2"
          placeholder="Type a few words…"
          aria-labelledby="byte-question"
          disabled={busy}
        ></textarea>
        <div class="actions">
          <button class="skip" type="button" onclick={skip} disabled={busy}>Skip</button>
          <button class="send" type="button" onclick={send} disabled={busy || !answer.trim()}>
            Send
          </button>
        </div>
      {/if}
    </section>
  {/if}
</main>

<style>
  main {
    padding: 10px; /* room for the card shadow inside the transparent window */
    height: 100vh;
  }

  .card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 18px;
    box-shadow: var(--shadow);
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    animation: pop 160ms ease-out;
  }

  .head {
    display: flex;
    gap: 12px;
    align-items: center;
    cursor: grab;
    user-select: none;
  }

  .byte {
    flex: none;
    width: 64px;
    height: 64px;
    object-fit: contain;
    border-radius: 12px;
  }

  .bubble {
    min-width: 0;
  }

  .project {
    display: inline-block;
    font-size: 11px;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .bubble p {
    margin: 0;
    font-weight: 600;
  }

  textarea {
    width: 100%;
    resize: none;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  button {
    padding: 6px 14px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: transparent;
  }

  .send {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-text);
    font-weight: 600;
  }

  button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.98);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .card {
      animation: none;
    }
  }
</style>
