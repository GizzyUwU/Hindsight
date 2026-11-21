//! The Hindsight event schema.
//!
//! # Privacy rule
//! Events never contain prompt text or code. [`EventMeta`] is a closed struct with no
//! free-text content fields: only lengths, a typed-vs-pasted ratio and hashes. Use
//! [`crate::privacy::Hasher`] to build those values from raw text.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Current event schema version. Bump when the serialized shape changes.
pub const SCHEMA_VERSION: u16 = 1;

/// What produced the event.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    ClaudeCode,
    Editor,
    Desktop,
    Daemon,
    Browser,
    Other(String),
}

impl Source {
    /// Parse a CLI `--source` value (`claude-code`, `claude_code`, ...).
    pub fn parse(s: &str) -> Source {
        match s.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "claude-code" => Source::ClaudeCode,
            "editor" => Source::Editor,
            "desktop" => Source::Desktop,
            "daemon" => Source::Daemon,
            "browser" => Source::Browser,
            other => Source::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    PromptSubmitted,
    AgentRunStarted,
    AgentRunFinished,
    ToolUsed,
    EditorActivity,
    DiffReviewed,
    CheckinAnswered,
    BrowserResearch,
    Commit,
    /// Keyboard or mouse input while an agent app (terminal, editor, Claude) was the focused
    /// window. Carries no detail about what the input was, only that someone was there.
    UserActive,
    /// The agent app stopped being the focused window: the user switched to another app or
    /// minimized it. Closes any open attention window at that moment.
    FocusLost,
}

impl EventKind {
    /// Signals that prove a human is present and paying attention.
    pub fn is_human_signal(self) -> bool {
        matches!(
            self,
            EventKind::PromptSubmitted
                | EventKind::EditorActivity
                | EventKind::DiffReviewed
                | EventKind::CheckinAnswered
                | EventKind::BrowserResearch
                | EventKind::Commit
                | EventKind::UserActive
        )
    }

    /// Signals produced by an AI agent working on its own.
    pub fn is_agent_signal(self) -> bool {
        matches!(
            self,
            EventKind::AgentRunStarted | EventKind::AgentRunFinished | EventKind::ToolUsed
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckinKind {
    /// Answer to one of Byte's questions.
    Question,
    /// A free-form note the user chose to write.
    Note,
    /// A manual "snapshot" marker (no screen capture, ever).
    Snapshot,
}

/// Privacy-safe event metadata. There is deliberately **no** field that can hold prompt
/// text, code, file contents or file paths. Unknown fields are rejected on deserialize
/// so a buggy producer cannot smuggle content through.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventMeta {
    /// Length (in chars) of the text this event is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_len: Option<u32>,
    /// Share of the text that was typed rather than pasted, 0..=1000 (per mille).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed_permille: Option<u16>,
    /// Keyed blake3 hash (hex) of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    /// Name of the tool used (e.g. `Edit`, `Bash`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Keyed hash of the agent session id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_hash: Option<String>,
    /// Keyed hash of the entity (file path, URL) the event touched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_hash: Option<String>,
    /// Programming language, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines_added: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines_removed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkin_kind: Option<CheckinKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub schema_version: u16,
    pub id: Uuid,
    /// Serialized as unix milliseconds.
    #[serde(with = "chrono::serde::ts_milliseconds")]
    pub ts: DateTime<Utc>,
    pub source: Source,
    pub kind: EventKind,
    /// Project name (usually the git repo root's directory name), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default)]
    pub meta: EventMeta,
}

impl Event {
    /// New event stamped with the current schema version and a fresh UUIDv7.
    pub fn new(ts: DateTime<Utc>, source: Source, kind: EventKind) -> Self {
        Event {
            schema_version: SCHEMA_VERSION,
            id: Uuid::now_v7(),
            ts,
            source,
            kind,
            project: None,
            meta: EventMeta::default(),
        }
    }

    pub fn with_project(mut self, project: Option<String>) -> Self {
        self.project = project;
        self
    }

    pub fn with_meta(mut self, meta: EventMeta) -> Self {
        self.meta = meta;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let e = Event::new(Utc::now(), Source::ClaudeCode, EventKind::ToolUsed);
        let json = serde_json::to_string(&e).unwrap();
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(e.id, back.id);
        assert_eq!(e.schema_version, SCHEMA_VERSION);
        // ts is unix millis
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(v["ts"].is_i64());
    }

    #[test]
    fn meta_rejects_unknown_fields() {
        let bad = r#"{"text_len":3,"prompt":"hello"}"#;
        assert!(serde_json::from_str::<EventMeta>(bad).is_err());
    }

    #[test]
    fn source_parse() {
        assert_eq!(Source::parse("claude-code"), Source::ClaudeCode);
        assert_eq!(Source::parse("Claude_Code"), Source::ClaudeCode);
        assert_eq!(Source::parse("zed"), Source::Other("zed".into()));
    }

    #[test]
    fn human_and_agent_signals_are_disjoint() {
        use EventKind::*;
        for k in [
            PromptSubmitted,
            AgentRunStarted,
            AgentRunFinished,
            ToolUsed,
            EditorActivity,
            DiffReviewed,
            CheckinAnswered,
            BrowserResearch,
            Commit,
        ] {
            assert_ne!(k.is_human_signal(), k.is_agent_signal(), "{k:?}");
        }
    }
}
