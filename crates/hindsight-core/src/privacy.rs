//! Privacy helpers. Raw text goes in, only length / ratio / hash comes out.
//!
//! Hashes are **keyed** blake3 with a per-device random key, so short, guessable
//! prompts or file paths cannot be brute-forced from a leaked hash.

use crate::event::EventMeta;

/// Keyed hasher for turning sensitive strings into opaque identifiers.
#[derive(Clone)]
pub struct Hasher {
    key: [u8; 32],
}

impl Hasher {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    /// Keyed blake3 hash of `text`, hex encoded.
    pub fn hash(&self, text: &str) -> String {
        blake3::keyed_hash(&self.key, text.as_bytes())
            .to_hex()
            .to_string()
    }

    /// Metadata for a prompt: length and hash only, never the text.
    pub fn prompt_meta(&self, prompt: &str, typed_permille: Option<u16>) -> EventMeta {
        EventMeta {
            text_len: Some(char_len(prompt)),
            typed_permille,
            content_hash: Some(self.hash(prompt)),
            ..EventMeta::default()
        }
    }
}

impl std::fmt::Debug for Hasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hasher(<redacted>)")
    }
}

/// Length in chars, saturating at `u32::MAX`.
pub fn char_len(text: &str) -> u32 {
    u32::try_from(text.chars().count()).unwrap_or(u32::MAX)
}

/// Typed-vs-pasted ratio in per mille (0..=1000). `None` when `total_chars == 0`.
pub fn typed_permille(typed_chars: u32, total_chars: u32) -> Option<u16> {
    if total_chars == 0 {
        return None;
    }
    let typed = u64::from(typed_chars.min(total_chars));
    u16::try_from((typed * 1000) / u64::from(total_chars)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Event, EventKind, Source};
    use chrono::Utc;

    #[test]
    fn hash_is_keyed_and_deterministic() {
        let a = Hasher::new([1; 32]);
        let b = Hasher::new([2; 32]);
        assert_eq!(a.hash("x"), a.hash("x"));
        assert_ne!(a.hash("x"), b.hash("x"));
        assert_eq!(a.hash("x").len(), 64);
    }

    #[test]
    fn prompt_text_never_serialized() {
        let secret = "my super secret api key sk-12345 and fn main() { }";
        let h = Hasher::new([7; 32]);
        let e = Event::new(Utc::now(), Source::ClaudeCode, EventKind::PromptSubmitted)
            .with_meta(h.prompt_meta(secret, Some(1000)));
        let json = serde_json::to_string(&e).unwrap();
        assert!(!json.contains("secret"));
        assert!(!json.contains("sk-12345"));
        assert!(!json.contains("fn main"));
        assert_eq!(e.meta.text_len, Some(char_len(secret)));
    }

    #[test]
    fn permille() {
        assert_eq!(typed_permille(0, 0), None);
        assert_eq!(typed_permille(50, 100), Some(500));
        assert_eq!(typed_permille(200, 100), Some(1000));
        assert_eq!(typed_permille(0, 10), Some(0));
    }

    #[test]
    fn char_len_counts_chars_not_bytes() {
        assert_eq!(char_len("héllo"), 5);
    }
}
