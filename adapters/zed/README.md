# Hindsight for Zed

Counts your hand coding in [Hindsight](../../README.md), with the same rules as the
[VS Code extension](../vscode/README.md). It talks only to the Hindsight daemon on your own
computer.

## How it works

Zed doesn't let extensions watch edits, so this extension adds a language server for every
language. The language server is the daemon itself, `hindsight-daemon lsp`: Zed tells it about
each change you make to an open file, and it keeps only the counts. It offers no
completions, hovers or diagnostics, and it doesn't slow typing down. All the extension
itself does is find the daemon.

## What it records

**Edits**: you typed in a file. Edits are batched per file and recorded every 15 seconds
while you type, on save, and when Zed closes. Each one says how many **keystrokes** changed
the file (and how many of those only deleted: Backspace, Delete) and how many characters
changed some other way: pastes, completions, edit
predictions, formatting, or the agent rewriting the file you have open. A file where you
typed nothing isn't recorded at all. As in VS Code, fewer than 20 keystrokes only count for
a minute either side, and a held-down key counts 3 times, not 30 times a second.

**Lines you typed**: as in VS Code, the language server follows each line of a file you
type in and remembers how much of it you typed. A line that is at least half keystrokes is
recorded (as a keyed hash) so a commit can tell your lines from the agent's.

The language server writes these straight into the daemon's database, the way the Claude
Code hooks do, so edits count even while the daemon isn't running.

## What's different from VS Code

Zed has no API for these, so the extension can't do them:

- **No status bar eye or effort ring.** Extensions can't add to Zed's status bar. Your
  effort is on the dashboard and in the tray.
- **No diff reviews.** Zed doesn't tell extensions what's on screen. Your agent's runs and
  your prompts still count (see [Zed's agent](#zeds-agent)).
- **No focus check.** A language server doesn't know which file you're looking at or whether
  Zed is focused. So when an agent edits a file you have open, Zed passes its change on as
  well. A large change (most agent edits) counts as "other", not typing, and is dropped if
  nothing was typed. A change of one or two characters can still pass for a keystroke.
- **No undo check.** Undoing a single character looks like typing it.
- **Remote projects aren't counted.** For a project opened over SSH, Zed runs language
  servers on the remote machine, where the daemon isn't installed.

## Zed's agent

The agent built into Zed's agent panel counts without this extension. It has no hooks, but
Zed saves every thread to `threads/threads.db` in its data folder (`~/.local/share/zed` on
Linux, `~/Library/Application Support/Zed` on macOS, `%LOCALAPPDATA%\Zed` on Windows) each
time a message is added. While the daemon runs, it checks that file every 3 seconds and
records what's new, as the Claude Code hooks would:

- **A message you send**: a prompt (its length and a keyed hash) and the start of a run.
- **Each tool call**: its name, and for `edit_file` and `write_file` the lines added and
  removed, the file's language and a keyed hash of its path. The lines the agent wrote are
  remembered as keyed hashes, to see later how many you kept.
- **The reply that ends the turn**: the run is over, with the tokens it used and the model.
  A run you stop ends when you send your next message.

Times are when the daemon noticed, a few seconds late at most. What the agent does while
the daemon isn't running isn't recorded. Threads the agent starts itself (`spawn_agent`)
count as the agent's work, never as your prompts. The file is only read, and nothing from a
thread is stored. Under **Settings**, "Zed agent" shows whether it's arriving.

Other agents you pick in the same panel, like Claude Code, Codex or Gemini, run on their own
(over ACP) and keep their threads to themselves. Claude Code there counts only if it runs
your Claude Code hooks; the rest don't count yet.

## Privacy

- **No file contents leave the language server, except the lines you typed, and those only
  as keyed hashes.** Zed sends file contents to every language server. This one keeps a copy
  of each open file in memory, to measure how much an edit replaced and to read the lines
  you typed, and never writes it anywhere. The daemon's database keeps only a keyed hash of
  each typed line, and only the count of them in each commit is uploaded.
- **The file path goes to the daemon's database, which never stores it.** The daemon works
  out the project (the git repo's folder name, or the Zed project folder's) and the language
  from it, and stores only a keyed hash of the path.

## Install

The Hindsight installer runs `hindsight-daemon connect`. If Zed is installed, `connect`
writes the daemon's path to `daemon-path` in the extension's work folder
(`~/.local/share/zed/extensions/work/hindsight` on Linux). That way Zed finds the daemon even
though the installer doesn't put it on your `PATH`.

The extension isn't in Zed's extension store yet. To add it by hand:

1. Install Rust with [rustup](https://rustup.rs) (Zed needs it to build extensions).
2. In Zed, run **zed: install dev extension** from the command palette and pick
   `adapters/zed`.

Zed looks for the daemon in this order:

1. The path in Zed's settings, if you set one. Zed then runs it without asking the
   extension, so give it the `lsp` argument too:

   ```json
   {
     "lsp": {
       "hindsight": {
         "binary": { "path": "/path/to/hindsight-daemon", "arguments": ["lsp"] }
       }
     }
   }
   ```

2. The `daemon-path` file that `connect` wrote.
3. `hindsight-daemon` on your `PATH`.

`HINDSIGHT_DATA_DIR` is respected, as it is everywhere else. To check that the extension is
running, open **zed: open language server logs** (or `dev: open language server logs`,
depending on your Zed version) and pick **Hindsight**. The first line says which database it
records into, and each time it records your edits it adds a line like
`hindsight: recorded 1 edit: 42 typed, 0 other`.

To turn it off for a language, or everywhere, leave it out of `language_servers`:

```json
{ "languages": { "Markdown": { "language_servers": ["!hindsight", "..."] } } }
```

## Tests

The extension itself only finds the daemon; the counting is in the daemon and tested there:

```sh
cargo test -p hindsight-daemon lsp typing   # from the repo root
cd adapters/zed && cargo check
```
