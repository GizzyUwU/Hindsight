//! Telling typing apart from everything else that changes a document, for the Zed language
//! server (`crate::lsp`). The same rules as the VS Code extension's
//! `adapters/vscode/src/typing.ts` and `EditBatch`, so an hour typed in either editor counts
//! the same.

use std::collections::HashMap;

use crate::editor::{EditorReport, ReportKind};

/// One change in a document edit: what was inserted, and how many characters it replaced.
#[derive(Debug, Clone, Copy)]
pub struct Change<'a> {
    pub text: &'a str,
    pub replaced: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Keystrokes that changed the document.
    pub typed: u32,
    /// Characters changed some other way: pasted, completed, formatted, or rewritten from
    /// outside (the agent editing an open file).
    pub other: u32,
}

/// A keystroke inserts at most this many visible characters: a letter, an auto-closed pair
/// like `()`, or Enter with its indentation.
pub const KEYSTROKE_MAX_CHARS: usize = 2;
/// The same keystroke again this soon is likely the key auto-repeating...
pub const REPEAT_GAP_MS: i64 = 150;
/// ...so only this many in a row count. Enough for `///` or `===`, not a held key.
pub const REPEAT_ALLOWED: u32 = 3;

fn visible_len(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

/// Whether one document edit looks like a single keystroke (on any number of cursors).
pub fn is_keystroke(changes: &[Change]) -> bool {
    !changes.is_empty()
        && changes
            .iter()
            .all(|c| visible_len(c.text) <= KEYSTROKE_MAX_CHARS)
}

/// What a keystroke did, ignoring where: two presses of the same key match.
fn signature(changes: &[Change]) -> String {
    let mut sig = String::new();
    for (i, c) in changes.iter().enumerate() {
        if i > 0 {
            sig.push('\0');
        }
        if c.replaced > 0 {
            sig.push('⌫');
        }
        let mut blank = false;
        for ch in c.text.chars() {
            if ch == ' ' || ch == '\t' {
                if !blank {
                    sig.push(' ');
                }
                blank = true;
            } else {
                sig.push(ch);
                blank = false;
            }
        }
    }
    sig
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Classifies document edits one at a time, remembering the last keystroke to spot a key
/// held down. One per document.
#[derive(Debug, Default)]
pub struct KeystrokeCounter {
    last: Option<String>,
    last_at: i64,
    run: u32,
}

impl KeystrokeCounter {
    /// What `changes`, made at `at` (unix ms), add.
    pub fn add(&mut self, changes: &[Change], at: i64) -> Counts {
        if changes.is_empty() {
            return Counts::default();
        }
        if !is_keystroke(changes) {
            self.last = None;
            let other = changes
                .iter()
                .map(|c| c.text.chars().count() + c.replaced)
                .sum();
            return Counts {
                typed: 0,
                other: count(other),
            };
        }
        let sig = signature(changes);
        if self.last.as_deref() == Some(sig.as_str()) && at - self.last_at <= REPEAT_GAP_MS {
            self.run += 1;
        } else {
            self.run = 1;
        }
        self.last = Some(sig);
        self.last_at = at;
        Counts {
            typed: u32::from(self.run <= REPEAT_ALLOWED),
            other: 0,
        }
    }
}

#[derive(Debug)]
struct Pending {
    file: Option<String>,
    workspace: Option<String>,
    typed: u32,
    other: u32,
    ts: i64,
}

/// Edits since the last flush, one entry per document.
#[derive(Debug, Default)]
pub struct EditBatch {
    pending: HashMap<String, Pending>,
}

impl EditBatch {
    pub fn add(
        &mut self,
        key: &str,
        file: Option<&str>,
        workspace: Option<&str>,
        c: Counts,
        at: i64,
    ) {
        if c.typed == 0 && c.other == 0 {
            return;
        }
        let p = self
            .pending
            .entry(key.to_string())
            .or_insert_with(|| Pending {
                file: file.map(str::to_string),
                workspace: workspace.map(str::to_string),
                typed: 0,
                other: 0,
                ts: at,
            });
        p.typed = p.typed.saturating_add(c.typed);
        p.other = p.other.saturating_add(c.other);
        p.ts = at;
    }

    /// Reports for everything pending, emptying the batch. A document where nothing was
    /// typed (a paste on its own, the agent rewriting an open file) is dropped: only typing
    /// shows someone was at the keyboard.
    pub fn drain(&mut self) -> Vec<EditorReport> {
        self.pending
            .drain()
            .filter(|(_, p)| p.typed > 0)
            .map(|(_, p)| EditorReport {
                kind: ReportKind::Edit,
                ts: Some(p.ts),
                file: p.file,
                workspace: p.workspace,
                typed_chars: p.typed,
                other_chars: p.other,
                // Only the Zed language server batches edits here.
                app: Some("Zed".into()),
            })
            .collect()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(text: &str) -> Change<'_> {
        Change { text, replaced: 0 }
    }

    #[test]
    fn a_letter_an_auto_closed_pair_and_enter_are_keystrokes() {
        assert!(is_keystroke(&[ins("a")]));
        assert!(is_keystroke(&[ins("()")]));
        assert!(is_keystroke(&[ins("\n        ")]));
        assert!(is_keystroke(&[Change {
            text: "",
            replaced: 1
        }]));
        assert!(!is_keystroke(&[ins("let x = 1;")]));
        assert!(!is_keystroke(&[]));
    }

    #[test]
    fn multiple_cursors_typing_count_once() {
        let mut k = KeystrokeCounter::default();
        let c = k.add(&[ins("x"), ins("x"), ins("x")], 0);
        assert_eq!(c, Counts { typed: 1, other: 0 });
    }

    #[test]
    fn pastes_and_completions_are_other() {
        let mut k = KeystrokeCounter::default();
        let c = k.add(
            &[Change {
                text: "println!",
                replaced: 3,
            }],
            0,
        );
        assert_eq!(
            c,
            Counts {
                typed: 0,
                other: 11
            }
        );
    }

    #[test]
    fn a_held_key_counts_three_times() {
        let mut k = KeystrokeCounter::default();
        let typed: u32 = (0..30).map(|i| k.add(&[ins("a")], i * 33).typed).sum();
        assert_eq!(typed, REPEAT_ALLOWED);
        // The same key again after a pause is a new press.
        assert_eq!(k.add(&[ins("a")], 10_000).typed, 1);
        // Different keys in quick succession all count.
        let mut k = KeystrokeCounter::default();
        let typed: u32 = "abcdefgh"
            .chars()
            .enumerate()
            .map(|(i, ch)| {
                let s = ch.to_string();
                k.add(&[ins(&s)], i as i64 * 40).typed
            })
            .sum();
        assert_eq!(typed, 8);
    }

    #[test]
    fn a_file_with_nothing_typed_is_not_reported() {
        let mut b = EditBatch::default();
        b.add(
            "file:///a.rs",
            Some("/a.rs"),
            None,
            Counts {
                typed: 0,
                other: 400,
            },
            1,
        );
        b.add(
            "file:///b.rs",
            Some("/b.rs"),
            Some("/"),
            Counts { typed: 1, other: 0 },
            2,
        );
        b.add(
            "file:///b.rs",
            Some("/b.rs"),
            Some("/"),
            Counts { typed: 1, other: 9 },
            3,
        );
        let out = b.drain();
        assert_eq!(out.len(), 1);
        let r = &out[0];
        assert_eq!(r.file.as_deref(), Some("/b.rs"));
        assert_eq!((r.typed_chars, r.other_chars, r.ts), (2, 9, Some(3)));
        assert!(b.is_empty());
    }
}
