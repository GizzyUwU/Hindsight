//! Maps Claude Code hook payloads (JSON on stdin) to Hindsight events.
//!
//! Field names follow the Claude Code hooks documentation
//! (<https://code.claude.com/docs/en/hooks>): every hook receives `session_id`, `cwd` and
//! `hook_event_name`; `UserPromptSubmit` adds `prompt`; `PostToolUse` adds `tool_name`,
//! `tool_input`, `tool_response`, `tool_use_id` and optionally `duration_ms`; `Stop` adds
//! `stop_hook_active` and `last_assistant_message`; `SessionStart` adds `source`, `model`.
//!
//! **Privacy:** the prompt, file paths, file contents and tool output are read only to
//! compute a length, a line count or a keyed hash. None of them is stored.

use std::path::Path;

use chrono::{DateTime, Utc};
use hindsight_core::privacy::Hasher;
use hindsight_core::{Event, EventKind, EventMeta, Source};
use serde::Deserialize;
use serde_json::Value;

/// The subset of the hook payload we read. Unknown fields are ignored.
#[derive(Debug, Default, Deserialize)]
pub struct HookInput {
    pub hook_event_name: Option<String>,
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    // UserPromptSubmit
    pub prompt: Option<String>,
    // PostToolUse
    pub tool_name: Option<String>,
    pub tool_input: Option<Value>,
    pub duration_ms: Option<u64>,
}

/// Decode raw stdin bytes. Hooks normally send UTF-8, but Windows PowerShell 5.1 can pipe
/// text with a UTF-8 BOM or as UTF-16LE, so tolerate both instead of dropping the event.
pub fn decode_stdin(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).trim().to_string()
}

/// Project name for a working directory: the git root's directory name, falling back to
/// the working directory's own name.
pub fn project_from_cwd(cwd: &str) -> Option<String> {
    let path = Path::new(cwd);
    let root = path
        .ancestors()
        .take(40)
        .find(|p| p.join(".git").exists())
        .unwrap_or(path);
    root.file_name().map(|n| n.to_string_lossy().into_owned())
}

pub fn language_from_path(path: &str) -> Option<&'static str> {
    let ext = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => "Rust",
        "py" => "Python",
        "js" | "mjs" | "cjs" => "JavaScript",
        "ts" | "mts" | "cts" => "TypeScript",
        "tsx" => "TSX",
        "jsx" => "JSX",
        "svelte" => "Svelte",
        "vue" => "Vue",
        "go" => "Go",
        "java" => "Java",
        "kt" => "Kotlin",
        "swift" => "Swift",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" => "C++",
        "cs" => "C#",
        "rb" => "Ruby",
        "php" => "PHP",
        "html" => "HTML",
        "css" | "scss" => "CSS",
        "json" => "JSON",
        "toml" => "TOML",
        "yml" | "yaml" => "YAML",
        "md" => "Markdown",
        "sql" => "SQL",
        "sh" | "bash" => "Shell",
        _ => return None,
    })
}

fn line_count(s: &str) -> u32 {
    u32::try_from(s.lines().count()).unwrap_or(u32::MAX)
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// (added, removed) line counts for an editing tool call, without keeping any text.
fn edit_lines(tool: &str, input: &Value) -> (Option<u32>, Option<u32>) {
    match tool {
        "Write" => (str_field(input, "content").map(line_count), None),
        "Edit" => (
            str_field(input, "new_string").map(line_count),
            str_field(input, "old_string").map(line_count),
        ),
        "MultiEdit" => {
            let edits = input.get("edits").and_then(Value::as_array);
            match edits {
                Some(edits) => {
                    let (mut a, mut r) = (0u32, 0u32);
                    for e in edits {
                        a = a.saturating_add(str_field(e, "new_string").map_or(0, line_count));
                        r = r.saturating_add(str_field(e, "old_string").map_or(0, line_count));
                    }
                    (Some(a), Some(r))
                }
                None => (None, None),
            }
        }
        _ => (None, None),
    }
}

/// Convert one hook payload into zero or more events.
pub fn map_hook(
    input: &HookInput,
    source: Source,
    now: DateTime<Utc>,
    hasher: &Hasher,
) -> Vec<Event> {
    let project = input.cwd.as_deref().and_then(project_from_cwd);
    let session_hash = input.session_id.as_deref().map(|s| hasher.hash(s));
    let new_event = |kind: EventKind, mut meta: EventMeta| {
        meta.session_hash.clone_from(&session_hash);
        Event::new(now, source.clone(), kind)
            .with_project(project.clone())
            .with_meta(meta)
    };

    match input.hook_event_name.as_deref() {
        Some("UserPromptSubmit") => {
            // Claude Code cannot tell us typed-vs-pasted, so that ratio stays unset.
            let prompt_meta = hasher.prompt_meta(input.prompt.as_deref().unwrap_or(""), None);
            vec![
                new_event(EventKind::PromptSubmitted, prompt_meta),
                new_event(EventKind::AgentRunStarted, EventMeta::default()),
            ]
        }
        Some("PostToolUse") => {
            let tool = input.tool_name.clone().unwrap_or_default();
            let mut meta = EventMeta {
                tool_name: Some(tool.clone()),
                duration_ms: input.duration_ms,
                ..EventMeta::default()
            };
            if let Some(ti) = &input.tool_input {
                let path = ["file_path", "notebook_path", "path"]
                    .iter()
                    .find_map(|k| str_field(ti, k));
                if let Some(p) = path {
                    meta.entity_hash = Some(hasher.hash(p));
                    meta.language = language_from_path(p).map(str::to_string);
                }
                (meta.lines_added, meta.lines_removed) = edit_lines(&tool, ti);
            }
            vec![new_event(EventKind::ToolUsed, meta)]
        }
        Some("Stop") => vec![new_event(EventKind::AgentRunFinished, EventMeta::default())],
        // SessionStart only tells us a session began; it carries no attention signal.
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hasher() -> Hasher {
        Hasher::new([9; 32])
    }

    fn parse(v: Value) -> HookInput {
        serde_json::from_value(v).unwrap()
    }

    fn map(v: Value) -> Vec<Event> {
        map_hook(&parse(v), Source::ClaudeCode, Utc::now(), &hasher())
    }

    #[test]
    fn prompt_submit_stores_length_and_hash_only() {
        let secret = "please refactor secret_function() in /home/me/private.rs";
        let events = map(json!({
            "session_id": "abc123",
            "transcript_path": "/x/y.jsonl",
            "cwd": "/home/me/proj",
            "permission_mode": "default",
            "hook_event_name": "UserPromptSubmit",
            "prompt": secret
        }));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, EventKind::PromptSubmitted);
        assert_eq!(events[1].kind, EventKind::AgentRunStarted);
        assert_eq!(events[0].meta.text_len, Some(secret.chars().count() as u32));
        assert!(events[0].meta.content_hash.is_some());
        let json = serde_json::to_string(&events).unwrap();
        assert!(!json.contains("secret_function"));
        assert!(!json.contains("private.rs"));
        assert!(!json.contains("abc123"), "session id must be hashed");
    }

    #[test]
    fn post_tool_use_edit_counts_lines_and_hashes_path() {
        let events = map(json!({
            "session_id": "s",
            "cwd": "/home/me/proj",
            "hook_event_name": "PostToolUse",
            "tool_name": "Edit",
            "tool_input": {
                "file_path": "/home/me/proj/src/main.rs",
                "old_string": "a\nb",
                "new_string": "a\nb\nc\nd"
            },
            "tool_response": {"filePath": "/home/me/proj/src/main.rs"},
            "tool_use_id": "toolu_1",
            "duration_ms": 12
        }));
        assert_eq!(events.len(), 1);
        let m = &events[0].meta;
        assert_eq!(events[0].kind, EventKind::ToolUsed);
        assert_eq!(m.tool_name.as_deref(), Some("Edit"));
        assert_eq!(m.lines_added, Some(4));
        assert_eq!(m.lines_removed, Some(2));
        assert_eq!(m.language.as_deref(), Some("Rust"));
        assert_eq!(m.duration_ms, Some(12));
        let json = serde_json::to_string(&events).unwrap();
        assert!(!json.contains("main.rs"));
        assert!(!json.contains("src/"));
    }

    #[test]
    fn write_and_multiedit_line_counts() {
        let w = map(json!({
            "hook_event_name": "PostToolUse", "tool_name": "Write",
            "tool_input": {"file_path": "/a.py", "content": "x\ny\nz\n"}
        }));
        assert_eq!(w[0].meta.lines_added, Some(3));
        let m = map(json!({
            "hook_event_name": "PostToolUse", "tool_name": "MultiEdit",
            "tool_input": {"file_path": "/a.py", "edits": [
                {"old_string": "a", "new_string": "b\nc"},
                {"old_string": "d\ne", "new_string": "f"}
            ]}
        }));
        assert_eq!(
            (m[0].meta.lines_added, m[0].meta.lines_removed),
            (Some(3), Some(3))
        );
    }

    #[test]
    fn bash_tool_keeps_no_command_text() {
        let events = map(json!({
            "hook_event_name": "PostToolUse", "tool_name": "Bash",
            "tool_input": {"command": "curl -H 'Authorization: sk-secret' https://x"},
            "tool_response": {"stdout": "top secret output"}
        }));
        let json = serde_json::to_string(&events).unwrap();
        assert!(!json.contains("sk-secret"));
        assert!(!json.contains("top secret"));
        assert_eq!(events[0].meta.tool_name.as_deref(), Some("Bash"));
    }

    #[test]
    fn stop_ends_the_run() {
        let events = map(json!({
            "hook_event_name": "Stop", "session_id": "s", "stop_hook_active": false,
            "last_assistant_message": "I changed secret stuff"
        }));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, EventKind::AgentRunFinished);
        assert!(!serde_json::to_string(&events)
            .unwrap()
            .contains("secret stuff"));
    }

    #[test]
    fn session_start_and_unknown_events_emit_nothing() {
        assert!(map(json!({"hook_event_name": "SessionStart", "source": "startup"})).is_empty());
        assert!(map(json!({"hook_event_name": "Notification"})).is_empty());
        assert!(map(json!({})).is_empty());
    }

    #[test]
    fn same_session_gets_same_hash_and_project_comes_from_cwd() {
        let a = map(json!({"hook_event_name": "Stop", "session_id": "s1", "cwd": "/w/proj"}));
        let b = map(json!({"hook_event_name": "Stop", "session_id": "s1", "cwd": "/w/proj"}));
        assert_eq!(a[0].meta.session_hash, b[0].meta.session_hash);
        assert_eq!(a[0].project.as_deref(), Some("proj"));
    }

    #[test]
    fn stdin_decoding_tolerates_boms_and_utf16() {
        let json = r#"{"hook_event_name":"Stop"}"#;
        assert_eq!(decode_stdin(json.as_bytes()), json);
        assert_eq!(decode_stdin(format!("\n{json}\n").as_bytes()), json);

        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(json.as_bytes());
        assert_eq!(decode_stdin(&bom), json);

        let mut utf16 = vec![0xFF, 0xFE];
        for u in json.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_stdin(&utf16), json);
        assert!(serde_json::from_str::<HookInput>(&decode_stdin(&utf16)).is_ok());
    }

    #[test]
    fn language_detection() {
        assert_eq!(language_from_path("a/b/c.svelte"), Some("Svelte"));
        assert_eq!(language_from_path("Makefile"), None);
    }

    #[test]
    fn project_falls_back_to_cwd_name() {
        assert_eq!(
            project_from_cwd("/definitely/not/a/repo/myproj").as_deref(),
            Some("myproj")
        );
    }
}
