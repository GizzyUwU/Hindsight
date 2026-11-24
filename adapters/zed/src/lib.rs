//! The Hindsight extension for Zed: counts your hand coding.
//!
//! Zed gives extensions no way to watch edits, so this one attaches a language server to
//! every language (see `extension.toml`), and that server is the Hindsight daemon itself:
//! `hindsight-daemon lsp` hears about each change to an open file and keeps only counts.
//! All this extension does is find the daemon. See README.md.

use std::fs;

use zed_extension_api::{self as zed, settings::LspSettings, LanguageServerId, Result};

/// Written into this extension's work directory by `hindsight-daemon connect`, which knows
/// where the installer put the daemon even when it isn't on `PATH`.
const DAEMON_PATH_FILE: &str = "daemon-path";
const DAEMON: &str = "hindsight-daemon";

struct Hindsight;

/// The daemon to run: the `lsp.hindsight.binary.path` setting, else where `connect` said it
/// is, else whatever is on `PATH`. (Zed itself handles a `binary.path` setting before asking
/// the extension, so the first case rarely gets here.)
fn daemon_path(setting: Option<String>, worktree: &zed::Worktree) -> Option<String> {
    let nonempty = |s: String| {
        let s = s.trim().to_string();
        (!s.is_empty()).then_some(s)
    };
    setting
        .and_then(nonempty)
        .or_else(|| fs::read_to_string(DAEMON_PATH_FILE).ok().and_then(nonempty))
        .or_else(|| worktree.which(DAEMON))
}

impl zed::Extension for Hindsight {
    fn new() -> Self {
        Hindsight
    }

    fn language_server_command(
        &mut self,
        id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let binary = LspSettings::for_worktree(id.as_ref(), worktree)
            .ok()
            .and_then(|s| s.binary);
        let (path, args, extra_env) = match binary {
            Some(b) => (b.path, b.arguments, b.env),
            None => (None, None, None),
        };
        let command = daemon_path(path, worktree).ok_or_else(|| {
            format!(
                "Hindsight: can't find {DAEMON}. Install Hindsight (it connects Zed for you), \
                 put {DAEMON} on your PATH, or set lsp.hindsight.binary.path in Zed's settings \
                 (with \"arguments\": [\"lsp\"])."
            )
        })?;
        let mut env = worktree.shell_env();
        env.extend(extra_env.into_iter().flatten());
        Ok(zed::Command {
            command,
            args: args.unwrap_or_else(|| vec!["lsp".to_string()]),
            env,
        })
    }
}

zed::register_extension!(Hindsight);
