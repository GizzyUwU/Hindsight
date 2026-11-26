// Telling typing apart from everything else that changes a document. Pure logic, no
// `vscode` import, so it can be tested with `node --test`.

/** One change in a document edit, as VS Code reports it. */
export interface TextChange {
  readonly text: string;
  /** Characters the change replaced. */
  readonly rangeLength: number;
}

export interface Counts {
  /** Keystrokes that changed the document. */
  typed: number;
  /** Characters changed some other way: pasted, completed, formatted, undone, or
   *  rewritten from outside (the agent editing an open file). */
  other: number;
  /** Of `typed`, the keystrokes that only deleted (Backspace, Delete, deleting a word). */
  deleted: number;
}

/** A keystroke inserts at most this many visible characters: a letter, an auto-closed
 *  pair like `()`, or Enter with its indentation. */
export const KEYSTROKE_MAX_CHARS = 2;
/** The same keystroke again this soon is likely the key auto-repeating... */
export const REPEAT_GAP_MS = 150;
/** ...so only this many in a row count. Enough for `///` or `===`, not a held key. */
export const REPEAT_ALLOWED = 3;

export function visibleLength(text: string): number {
  return [...text.replace(/\s+/g, '')].length;
}

/** Whether one document edit looks like a single keystroke (on any number of cursors). */
export function isKeystroke(changes: readonly TextChange[]): boolean {
  return changes.length > 0 && changes.every((c) => visibleLength(c.text) <= KEYSTROKE_MAX_CHARS);
}

/** Whether a keystroke only deleted: every change removes text and inserts nothing. */
export function isDeletion(changes: readonly TextChange[]): boolean {
  return changes.length > 0 && changes.every((c) => c.text === '' && c.rangeLength > 0);
}

/** What a keystroke did, ignoring where: two presses of the same key match. */
function signature(changes: readonly TextChange[]): string {
  return changes
    .map((c) => (c.rangeLength > 0 ? '⌫' : '') + c.text.replace(/[ \t]+/g, ' '))
    .join('\u0000');
}

/** Classifies document edits one at a time, remembering the last keystroke to spot a key
 *  held down. One instance per document. */
export class KeystrokeCounter {
  private last: string | undefined;
  private lastAt = -Infinity;
  private run = 0;

  /** What `changes`, made at `at` (ms), add. `undoRedo`: they came from undo or redo,
   *  which isn't typing however small. */
  add(changes: readonly TextChange[], at: number, undoRedo = false): Counts {
    if (changes.length === 0) {
      return { typed: 0, other: 0, deleted: 0 };
    }
    if (undoRedo || !isKeystroke(changes)) {
      this.last = undefined;
      const other = changes.reduce((n, c) => n + c.text.length + c.rangeLength, 0);
      return { typed: 0, other, deleted: 0 };
    }
    const sig = signature(changes);
    if (sig === this.last && at - this.lastAt <= REPEAT_GAP_MS) {
      this.run += 1;
    } else {
      this.run = 1;
    }
    this.last = sig;
    this.lastAt = at;
    const typed = this.run <= REPEAT_ALLOWED ? 1 : 0;
    return { typed, other: 0, deleted: isDeletion(changes) ? typed : 0 };
  }
}

// ---- which lines you typed -------------------------------------------------------------
// The same rules as `LineTracker` in the daemon's `crates/hindsight-daemon/src/typing.rs`,
// which the Zed language server uses.

/** A line counts as typed when at least this share of its visible characters was typed:
 *  the rest pasted, completed or written by the agent. */
export const TYPED_SHARE_MIN = 0.5;
/** Shortest trimmed line worth reporting, as commits count them: `}` or `fi` says
 *  nothing about who wrote the code. */
export const MIN_TRACKED_LINE = 12;
/** Longest line reported; longer ones are minified or generated, not typed. */
export const MAX_TYPED_LINE_CHARS = 2_000;
/** Most lines reported for one document at a time; the rest go next time. */
export const MAX_TYPED_LINES = 1_000;

/** One change, located by line: lines `startLine..=endLine` of the document as it was are
 *  replaced, from somewhere in the first to somewhere in the last. */
export interface LineEdit {
  readonly startLine: number;
  readonly endLine: number;
  readonly text: string;
  /** Characters it replaced. */
  readonly rangeLength: number;
  /** Visible characters the first line keeps before the change and the last line keeps
   *  after it, when known. They decide how a line split in two shares what was known about
   *  it; without them the second half starts with nothing known. */
  readonly around?: readonly [number, number];
}

interface LineState {
  typed: number;
  other: number;
  /** What was last reported for this line. */
  sent?: string;
}

function isTyped(s: LineState): boolean {
  return s.typed > 0 && s.typed >= (s.typed + s.other) * TYPED_SHARE_MIN;
}

/** Which lines of one document you typed. Every change to the document goes through
 *  `apply`, typed or not, so lines keep their history as lines above them come and go. A
 *  line nothing is known about (it was there before the file was opened) is never
 *  reported. */
export class LineTracker {
  private lines = new Map<number, LineState>();

  get size(): number {
    return this.lines.size;
  }

  /** Apply one change. `typed`: it was a counted keystroke. */
  apply(e: LineEdit, typed: boolean): void {
    const s = e.startLine;
    const end = Math.max(e.endLine, s);
    const pieces = e.text.split('\n');
    const k = pieces.length - 1;

    // The lines it replaced become one, minus what it removed, in proportion: the
    // characters removed could be typed ones or not.
    const merged: LineState = { typed: 0, other: 0, sent: this.lines.get(s)?.sent };
    const below: [number, LineState][] = [];
    for (const [line, st] of this.lines) {
      if (line >= s && line <= end) {
        merged.typed += st.typed;
        merged.other += st.other;
      } else if (line > end) {
        below.push([line, st]);
      }
    }
    for (let line = s; line <= end; line++) {
      this.lines.delete(line);
    }
    for (const [line] of below) {
      this.lines.delete(line);
    }
    const total = merged.typed + merged.other;
    if (e.rangeLength >= total) {
      merged.typed = 0;
      merged.other = 0;
    } else {
      const [t, o] = [merged.typed, merged.other];
      merged.typed -= Math.floor((e.rangeLength * t) / total);
      merged.other -= Math.floor((e.rangeLength * o) / total);
    }

    // A line split in two shares what is known about it by how much of it each half keeps.
    const head = { ...merged };
    const tail: LineState = { typed: 0, other: 0 };
    if (k > 0 && e.around && e.around[0] + e.around[1] > 0) {
      const [pre, suf] = e.around;
      tail.typed = Math.floor((merged.typed * suf) / (pre + suf));
      tail.other = Math.floor((merged.other * suf) / (pre + suf));
      head.typed -= tail.typed;
      head.other -= tail.other;
    }
    const put = (line: number, st: LineState, piece: string) => {
      const v = visibleLength(piece);
      if (typed) {
        st.typed += v;
      } else {
        st.other += v;
      }
      if (st.typed + st.other > 0) {
        this.lines.set(line, st);
      }
    };
    put(s, head, pieces[0]);
    for (let i = 1; i < k; i++) {
      put(s + i, { typed: 0, other: 0 }, pieces[i]);
    }
    if (k > 0) {
      put(s + k, tail, pieces[k]);
    }

    // Lines below move up or down.
    const delta = k - (end - s);
    for (const [line, st] of below) {
      if (line + delta >= 0) {
        this.lines.set(line + delta, st);
      }
    }
  }

  /** Forget everything: the whole document was replaced. */
  clear(): void {
    this.lines.clear();
  }

  /** The text of lines you mostly typed, trimmed, that changed since they were last
   *  reported, marking them reported. `line(i)` is line `i` of the document now. */
  takeTyped(line: (i: number) => string | undefined): string[] {
    const out: string[] = [];
    const sorted = [...this.lines.entries()].sort((a, b) => a[0] - b[0]);
    for (const [i, st] of sorted) {
      if (out.length >= MAX_TYPED_LINES) {
        break;
      }
      if (!isTyped(st)) {
        continue;
      }
      const text = line(i)?.trim();
      if (text === undefined) {
        continue;
      }
      const chars = [...text].length;
      if (chars < MIN_TRACKED_LINE || chars > MAX_TYPED_LINE_CHARS || st.sent === text) {
        continue;
      }
      st.sent = text;
      out.push(text);
    }
    return out;
  }
}
