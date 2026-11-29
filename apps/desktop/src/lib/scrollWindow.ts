import type { Action } from 'svelte/action';

/**
 * For a list that can grow long, newest entry first: the element scrolls inside a window the
 * page gave it (max-height and overflow-y in the caller's CSS). This opens it at the top, on the
 * latest entry, keeps it there while new entries arrive (unless the reader scrolled down), and
 * fades whichever edge has more beyond it. `fade` is how tall the fade is, in px.
 */
export const scrollWindow: Action<HTMLElement, number | undefined> = (node, fade = 28) => {
  let pinned = true;

  const paint = () => {
    const less = node.scrollTop > 2;
    const more = node.scrollTop + node.clientHeight < node.scrollHeight - 2;
    const mask = `linear-gradient(to bottom, transparent, #000 ${less ? fade : 0}px, #000 calc(100% - ${more ? fade : 0}px), transparent)`;
    node.style.maskImage = mask;
    node.style.setProperty('-webkit-mask-image', mask);
    pinned = !less;
  };

  const stick = () => {
    if (pinned) node.scrollTop = 0;
    paint();
  };

  node.addEventListener('scroll', paint, { passive: true });
  // The window or its contents changed size (a new session, a note, a resize).
  const resize = new ResizeObserver(stick);
  resize.observe(node);
  for (const child of node.children) resize.observe(child);
  const mutate = new MutationObserver(() => {
    for (const child of node.children) resize.observe(child);
    stick();
  });
  mutate.observe(node, { childList: true, subtree: true });

  stick();

  return {
    destroy() {
      node.removeEventListener('scroll', paint);
      resize.disconnect();
      mutate.disconnect();
    }
  };
};
