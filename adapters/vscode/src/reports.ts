// What the extension tells the daemon (`POST /v1/editor`), and the bookkeeping that
// decides when. Pure logic, no `vscode` import.

import type { Counts } from './typing';

export interface Report {
  /** `lines`: the text of lines you typed (see `LineTracker`), which the daemon key-hashes
   *  and keeps on this computer only, to tell your committed lines from the agent's.
   *  `read`: you spent a while reading a file (not a diff); the daemon counts it as a review
   *  only if an agent edited the file since you last reviewed it. */
  kind: 'edit' | 'review' | 'read' | 'lines';
  /** Unix ms: the last change in the batch, or when the review or read was done. */
  ts: number;
  /** Absolute path, sent only to the daemon on this computer, which hashes it. */
  file?: string;
  /** The workspace folder holding the file, to name the project outside a git repo. */
  workspace?: string;
  typed_chars?: number;
  other_chars?: number;
  /** Of `typed_chars`, the keystrokes that only deleted. `edit` reports only. */
  deleted_keys?: number;
  /** `lines` reports only. */
  lines?: string[];
  /** The editor this runs in (`vscode.env.appName`: "Visual Studio Code", "Cursor"...),
   *  so the dashboard can name it. Added by `Daemon.send`. */
  app?: string;
}

interface Pending {
  file?: string;
  workspace?: string;
  typed: number;
  other: number;
  deleted: number;
  ts: number;
}

/** Edits since the last flush, one entry per document. */
export class EditBatch {
  private pending = new Map<string, Pending>();

  add(key: string, file: string | undefined, workspace: string | undefined, c: Counts, at: number): void {
    if (c.typed === 0 && c.other === 0) {
      return;
    }
    const p = this.pending.get(key) ?? { file, workspace, typed: 0, other: 0, deleted: 0, ts: at };
    p.typed += c.typed;
    p.other += c.other;
    p.deleted += c.deleted;
    p.ts = at;
    this.pending.set(key, p);
  }

  /** Reports for everything pending, emptying the batch. A document where nothing was
   *  typed (a paste on its own, the agent rewriting an open file) is dropped: only typing
   *  shows someone was at the keyboard. */
  drain(): Report[] {
    const out: Report[] = [];
    for (const p of this.pending.values()) {
      if (p.typed > 0) {
        out.push({
          kind: 'edit',
          ts: p.ts,
          file: p.file,
          workspace: p.workspace,
          typed_chars: p.typed,
          other_chars: p.other,
          deleted_keys: p.deleted,
        });
      }
    }
    this.pending.clear();
    return out;
  }
}

/** How long a diff (or a file) must be on screen, with the window focused, to count as
 *  reviewed (or read). */
export const REVIEW_DWELL_MS = 15_000;
/** Diffs remembered as already reviewed. */
const REVIEWED_MAX = 500;

/** Spots a diff being reviewed: on screen for `REVIEW_DWELL_MS` in one go, scrolled or
 *  clicked in at least once, and not reviewed before. A diff is keyed by its content, so
 *  reopening the same diff doesn't count again, but the agent changing the file does. */
export class ReviewTracker {
  private current: { key: string; since: number; interacted: boolean } | undefined;
  private reviewed = new Set<string>();

  /** The diff now on screen; `undefined` when there is none or the window lost focus. */
  show(key: string | undefined, at: number): void {
    if (key === this.current?.key) {
      return;
    }
    this.current = key === undefined ? undefined : { key, since: at, interacted: false };
  }

  /** You scrolled or clicked in the diff on screen. */
  interact(): void {
    if (this.current) {
      this.current.interacted = true;
    }
  }

  /** The key of the diff on screen, once, when it has just counted as reviewed. */
  check(at: number): string | undefined {
    const c = this.current;
    if (!c || !c.interacted || at - c.since < REVIEW_DWELL_MS || this.reviewed.has(c.key)) {
      return undefined;
    }
    this.reviewed.add(c.key);
    if (this.reviewed.size > REVIEWED_MAX) {
      const oldest = this.reviewed.values().next().value;
      if (oldest !== undefined) {
        this.reviewed.delete(oldest);
      }
    }
    return c.key;
  }
}

/** 32-bit FNV-1a, to tell diffs apart locally. Never sent anywhere. */
export function fnv1a(text: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(16);
}

/** `1h 05m`, or `12m`. */
export function formatEffort(seconds: number): string {
  const m = Math.floor(seconds / 60);
  const h = Math.floor(m / 60);
  return h > 0 ? `${h}h ${String(m % 60).padStart(2, '0')}m` : `${m}m`;
}
