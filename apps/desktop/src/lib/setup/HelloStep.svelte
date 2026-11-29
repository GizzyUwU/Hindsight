<script lang="ts">
  import { next, say } from './flow.svelte';

  say('wave', 'Hey, I’m Byte! I’ll show you around. This only takes a couple of minutes.');

  // Lucide keyboard, message-circle and refresh-cw (lucide.dev, ISC licence).
  const points = [
    {
      icon: '<path d="M10 8h.01"/><path d="M12 12h.01"/><path d="M14 8h.01"/><path d="M16 12h.01"/><path d="M18 8h.01"/><path d="M6 8h.01"/><path d="M7 16h10"/><path d="M8 12h.01"/><rect width="20" height="16" x="2" y="4" rx="2"/>',
      title: 'It only counts real work',
      text: 'Step away and the clock pauses.'
    },
    {
      icon: '<path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/>',
      title: 'Byte checks in',
      text: 'A quick sentence is all he needs.'
    },
    {
      icon: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
      title: 'Your hours follow you',
      text: 'Every computer you use adds up.'
    }
  ];
</script>

<section class="su-step" aria-labelledby="hello-h">
  <header class="su-head">
    <h1 id="hello-h" class="su-title">Welcome to Hindsight</h1>
  </header>

  <ul class="points">
    {#each points as p, i (p.title)}
      <li style:--i={i}>
        <span class="st-glyph">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{@html p.icon}</svg>
        </span>
        <div>
          <h2>{p.title}</h2>
          <p>{p.text}</p>
        </div>
      </li>
    {/each}
  </ul>

  <footer class="su-foot">
    <button class="btn btn--primary" type="button" onclick={next}>Get started</button>
  </footer>
</section>

<style>
  /* Three side by side, each centred under its glyph; one column when narrow. */
  .points {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--s-5);
    margin: var(--s-2) 0;
    padding: 0;
    list-style: none;
  }

  .points li {
    display: grid;
    justify-items: center;
    align-content: start;
    gap: var(--s-3);
    text-align: center;
    animation: rise 360ms calc(120ms + var(--i) * 70ms) var(--ease-enter) both;
  }

  @container (max-width: 520px) {
    .points {
      grid-template-columns: minmax(0, 1fr);
    }

    .points li {
      grid-template-columns: 44px minmax(0, 1fr);
      justify-items: start;
      text-align: left;
    }
  }

  h2 {
    font-size: 16px;
    font-weight: 600;
    line-height: 1.35;
    letter-spacing: -0.01em;
  }

  p {
    max-width: 30ch;
    margin-top: 4px;
    font-size: 15px;
    line-height: 1.5;
    color: var(--muted);
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
</style>
