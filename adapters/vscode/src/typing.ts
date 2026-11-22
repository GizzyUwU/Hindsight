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
}

/** A keystroke inserts at most this many visible characters: a letter, an auto-closed
 *  pair like `()`, or Enter with its indentation. */
export const KEYSTROKE_MAX_CHARS = 2;
/** The same keystroke again this soon is likely the key auto-repeating... */
export const REPEAT_GAP_MS = 150;
/** ...so only this many in a row count. Enough for `///` or `===`, not a held key. */
export const REPEAT_ALLOWED = 3;

function visibleLength(text: string): number {
  return [...text.replace(/\s+/g, '')].length;
}

/** Whether one document edit looks like a single keystroke (on any number of cursors). */
export function isKeystroke(changes: readonly TextChange[]): boolean {
  return changes.length > 0 && changes.every((c) => visibleLength(c.text) <= KEYSTROKE_MAX_CHARS);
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
      return { typed: 0, other: 0 };
    }
    if (undoRedo || !isKeystroke(changes)) {
      this.last = undefined;
      const other = changes.reduce((n, c) => n + c.text.length + c.rangeLength, 0);
      return { typed: 0, other };
    }
    const sig = signature(changes);
    if (sig === this.last && at - this.lastAt <= REPEAT_GAP_MS) {
      this.run += 1;
    } else {
      this.run = 1;
    }
    this.last = sig;
    this.lastAt = at;
    return { typed: this.run <= REPEAT_ALLOWED ? 1 : 0, other: 0 };
  }
}
