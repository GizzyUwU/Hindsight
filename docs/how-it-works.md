# How Hindsight works

How time is counted, and how the pieces fit together. For what leaves your computer, see [privacy.md](privacy.md).

## How time is counted

Every *human signal* (a prompt, editor activity, a diff review, answering Byte, browser
research, a commit, stopping the agent, or keyboard/mouse input while your agent's app is the
focused window)
opens or extends an **attention window** of 35 seconds. Switching to another app or
minimizing the agent closes the window immediately, unless it was a quick look: back in your
agent's app within 15 seconds (checking the browser or a message) still counts. Answering
Byte is never leaving.

- **Hands-on**: you were typing, clicking or prompting. It is the time between consecutive
  human signals, as long as the gap is within the window and you didn't switch away. While
  an agent is working, keyboard and mouse input alone is Watching, not Hands-on, except for
  the time it takes to write the prompt you then send.
- **Watching**: the agent was working and you were there, hands off. It is agent run time
  inside an open window that isn't already Hands-on, and it only counts if you **react
  within 20 seconds** afterwards (answer the agent, scroll its output, review the diff).
  Someone watching reacts quickly; someone on their phone comes back minutes later.
- **Unattended**: the agent was working and nobody was there. It is shown, never counted.
- **Several agents at once**: keeping an eye on two agents and switching between them counts
  in full, but once: two agents never add up to more than the clock. When runs overlap, the
  time goes to the session you prompted most recently, and the other one isn't Unattended,
  since you were there.
- **Contribution**: being there isn't the same as working. Keyboard and mouse input proves
  you're at the computer, but time only counts **within 5 minutes of a contribution**, before
  or after it: a prompt, an edit in your editor, a diff review, an answer to Byte, browser
  research or your own commit. Scrolling while the agent one-shots a project earns 5 minutes,
  not the hour it took. Byte asks a question shortly before those 5 minutes run out while an
  agent is working, so if you are following along, answering keeps your time counting. You
  can snooze him for 30 minutes, an hour or two from the tray or Settings → Tracking; while
  he's snoozed, nothing reminds you before those 5 minutes run out.
  - A **quick reply** (a prompt or answer under 20 characters, like "continue" or "ok")
    only reaches 1 minute either side, so typing "continue" every few minutes doesn't keep
    the clock running. Neither does sending a prompt you already sent in the last hour.
  - A **prompt** (or answer to Byte) reaches back only as long as writing it takes, at 3
    characters a second: 1 minute for a short one, the full 5 for about 900 characters.
  - A prompt given to a headless agent (`claude -p`, `codex exec`) isn't one: nobody typed
    it into a session, and a script can send one every few seconds. Typing a one-off by hand
    loses only that prompt's reach.
  - Neither is a prompt with no keyboard or mouse input in the agent app within 25 seconds
    of it, on the same computer: a script typing into the agent's session while you're away
    earns nothing.
  - **Stopping the agent** (Esc in Claude Code) shows you were watching, and counts as a
    quick reply.
  - An **edit** means typing in a file, as the [VS Code](../adapters/vscode/README.md) and
    [Zed](../adapters/zed/README.md) extensions count it: keystrokes, not pastes, completions or a held-down key. Fewer than 20
    keystrokes are a quick reply. Opening files or moving the cursor around only shows
    you're there, like scrolling.
  - A **diff review** counts once per diff, after 15 seconds on screen with some scrolling.
    Reading a file the agent edited (15 seconds, with some scrolling, before the next
    review of it) counts as reviewing its change, so reviews count where the agent shows
    them inline (Cursor, Antigravity) or not at all.
  - **Reading** a finished result counts for as long as it takes to read, even without a
    contribution: the text the agent showed you at 15 characters a second, plus the lines it
    changed at 2 a second, from 30 seconds up to 5 minutes. Its hidden thinking and the code
    its tools wrote don't count as text to read. (OpenCode, and runs recorded before this
    was counted, use output tokens at 4 a second instead.)
- **Effort** is Hands-on plus Watching. **Total** is Effort plus Unattended.
- A run you stop in Claude Code ends when you stopped it. Claude Code doesn't report that, so
  the daemon finds it in the session's transcript at your next prompt; one found more than 10
  minutes later is left out. Any other run that never reports "finished" is closed at your
  next prompt or shortly after the agent's last activity.

**The server does the counting.** Your computer uploads its events and the server computes
all of the above with one set of rules for everyone, across all your devices together (so two
computers can't count the same minutes twice, and switching apps on one doesn't stop the
clock on the other). A modified client can't report hours it didn't
earn. When the server can't be reached, the app shows a local estimate and says so.

The server also checks the events themselves. Events no real client sends (dated before
Hindsight existed, or with impossible counts) earn nothing, and neither does an event that
reached the server before it happened. History can't be added after the fact either: with
each upload of new events (at most every 5 minutes) the server hands the daemon a signed
receipt, which the daemon seals into its chain, and an event sealed after a receipt but dated
more than 20 minutes before it earns nothing. Activity that looks forged is flagged for a
person to review. A flag never changes your time by itself.

Next to the time, the dashboard shows how the work went, so a project you fought through looks
different from one the agent wrote in one go:

- **Code by you**: of the lines your commits add to code files, the share you typed yourself
  in VS Code (or Cursor, Windsurf...) or Zed with the Hindsight extension. A line counts as
  yours when at least half of it was keystrokes; anything else (the agent's edits and shell
  commands, pastes, inline suggestions, generated files) isn't. Code typed in an editor
  without the extension doesn't count as yours, and neither do commits from before typed
  lines were tracked.
- **Rework rounds**: prompts that sent the agent back to change a file it had already changed
  that day. The agent revising its own work in one go doesn't count; you looking at the result
  and asking for another pass does.
- **Failures you steered through**: a tool call failed (a command, an edit that didn't
  apply), you then wrote the agent a real prompt in that session, and the same tool worked
  afterwards. The agent getting past a failure by itself doesn't count, and neither does
  "try again". Shown, never credited.
- **AI code kept**: of the lines the agent wrote, the share still in the repo a week later.
- **Reprompts per session**: prompts after the first in each agent session.

The **Usage** tab shows what your agents used: tokens by model, agent, project and day, and
what they would have cost at API prices (Claude, OpenAI, Gemini and other providers' models).
In the app, set your AI subscriptions per month (Settings → Tracking) to compare that with what
you pay.

The exact rules, with tests for overlapping windows, idle gaps and agents that outlive the
window, live in [`crates/hindsight-core/src/attention.rs`](../crates/hindsight-core/src/attention.rs).

## Architecture

```
  Claude Code hooks ─┐
  Codex hooks        ┤
  Cursor hooks       ┤
  Antigravity hooks  ┤
  OpenCode plugin    ┤
  Zed agent threads  ┤
  VS Code extension  ┤
  Zed extension      ┼─▶  hindsight-daemon  (one small Rust binary)
  WakaTime (legacy) ─┘     │  SQLite: events + hash-chained batches
                           │  local API on 127.0.0.1:5292 (token file)
                           │
  Hindsight app (Tauri) ◀──┤  tray, Byte, dashboard, setup, snapshots;
                           │  keeps the daemon running, connects your tools,
                           │  updates itself from GitHub Releases
                           │
                           │  every minute: new hash-chained event batches
                           ▼
                    hindsight-server  (axum + Postgres)
                      ├─ Hack Club Auth login, device-code login for daemons
                      ├─ /api/v1/batches (verify chain, store events, compute time, receipts)
                      ├─ /api/v1/extras (kept-code counts, day summaries, settings)
                      ├─ /api/v1/history, /api/v1/rollups (your days, across your computers)
                      ├─ /api/v1/snapshots, /api/v1/evidence (pictures, and proving them)
                      ├─ /api/v1/me, /api/v1/devices (profile, your computers)
                      ├─ /api/v1/recap, /api/v1/users/{name}/stats (WakaTime-shaped)
                      ├─ the website and dashboard (/, /today, /projects, /usage, ...)
                      ├─ /admin (the private review panel, when configured)
                      ├─ /api/v1/api-keys, /api/v1/my/* (your keys, your own time)
                      ├─ /api/review/v1 (Review API for promoted keys, signed claims)
                      ├─ /oauth/* ("Sign in with Hindsight" for program sites)
                      └─ /ws live dashboard updates
```

The dashboard is the same in the app and on the website: Home, Today, Projects, Usage,
Recaps and Snapshots, plus Settings. The app draws it from the daemon (and falls back to a local
estimate offline); the website is drawn by the server.

| Path                       | What it is                                                                  |
| -------------------------- | --------------------------------------------------------------------------- |
| `crates/hindsight-core`    | Event schema, privacy helpers, hash chain, attention windows, pricing, API types |
| `crates/hindsight-daemon`  | Local collector and CLI: `run`, `emit`, `status`, `login`, `connect`, `presence` |
| `crates/hindsight-server`  | Central API, crediting, web dashboard, migrations, Hack Club Auth           |
| `apps/desktop`             | Tauri v2 + SvelteKit: tray, Byte, dashboard, first-run setup, updates       |
| `website`                  | Landing page and the dashboard's stylesheets and scripts, served by the server |
| `adapters/claude-code`     | Hook config and install guide for Claude Code                               |
| `adapters/codex`           | Hook config and install guide for Codex (CLI, desktop app, VS Code)         |
| `adapters/cursor`          | Hook config and install guide for Cursor's agent and Tab                    |
| `adapters/antigravity`     | Hook config and install guide for Antigravity's agent (app, IDE, `agy` CLI) |
| `adapters/opencode`        | Plugin and install guide for OpenCode                                       |
| `adapters/vscode`          | VS Code extension (also Cursor, Antigravity, Windsurf): edits and diff reviews |
| `adapters/zed`             | Zed extension: edits, through the daemon's `lsp` language server            |
| `deploy`                   | Docker Compose stack and guide for running the server                       |
| `scripts`                  | Installer build, release file names, update manifest, winget manifests      |
