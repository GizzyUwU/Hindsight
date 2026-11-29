# Hindsight

An open-source time tracker for [Hack Club](https://hackclub.com) that counts **both hand
coding and AI-assisted work**, and only while *you* are paying attention.

A small desktop mascot, **Byte** (a cat), pops up now and then while your AI agent is running
and you've gone quiet, and asks one short question about what it's doing. Answering proves you
are following along, and keeps the clock running. Walk away, or just sit and scroll while the
agent builds everything, and the clock stops, however long the agent keeps going.

Licensed under the [GNU AGPLv3](LICENSE).

## How time is counted

Every *human signal* (a prompt, editor activity, a diff review, answering Byte, browser
research, a commit, stopping the agent, or keyboard/mouse input while your agent's app is the
focused window)
opens or extends an **attention window** of 35 seconds. Switching to another app or
minimizing the agent closes the window immediately.

- **Hands-on**: you were typing, clicking or prompting. It is the time between consecutive
  human signals, as long as the gap is within the window and you didn't switch away. While
  an agent is working, keyboard and mouse input alone is Watching, not Hands-on, except for
  the time it takes to write the prompt you then send.
- **Watching**: the agent was working and you were there, hands off. It is agent run time
  inside an open window that isn't already Hands-on, and it only counts if you **react
  within 20 seconds** afterwards (answer the agent, scroll its output, review the diff).
  Someone watching reacts quickly; someone on their phone comes back minutes later.
- **Unattended**: the agent was working and nobody was there. It is shown, never counted.
- **One agent at a time**: nobody reviews two agents at once. When runs overlap, only the
  session you prompted most recently is credited; the other one's overlap is Unattended.
- **Contribution**: being there isn't the same as working. Keyboard and mouse input proves
  you're at the computer, but time only counts **within 5 minutes of a contribution**, before
  or after it: a prompt, an edit in your editor, a diff review, an answer to Byte, browser
  research or your own commit. Scrolling while the agent one-shots a project earns 5 minutes,
  not the hour it took. Byte asks a question shortly before those 5 minutes run out while an
  agent is working, so if you are following along, answering keeps your time counting.
  - A **quick reply** (a prompt or answer under 20 characters, like "continue" or "ok")
    only reaches 1 minute either side, so typing "continue" every few minutes doesn't keep
    the clock running. Neither does sending a prompt you already sent in the last hour.
  - A **prompt** (or answer to Byte) reaches back only as long as writing it takes, at 3
    characters a second: 1 minute for a short one, the full 5 for about 900 characters.
  - A prompt given to headless Claude Code (`claude -p`) isn't one: nobody typed it into a
    session, and a script can send one every few seconds. Typing a one-off `claude -p` by hand loses only that prompt's reach.
  - Neither is a prompt with no keyboard or mouse input in the agent app within 25 seconds
    of it, on the same computer: a script typing into the agent's session while you're away
    earns nothing.
  - **Stopping the agent** (Esc in Claude Code) shows you were watching, and counts as a
    quick reply.
  - An **edit** means typing in a file, as the [VS Code](adapters/vscode/README.md) and
    [Zed](adapters/zed/README.md) extensions count it: keystrokes, not pastes, completions or a held-down key. Fewer than 20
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
- **AI code kept** and **reprompts per session**, as before.

The exact rules, with tests for overlapping windows, idle gaps and agents that outlive the
window, live in [`crates/hindsight-core/src/attention.rs`](crates/hindsight-core/src/attention.rs).

## Privacy

- **Prompt text and code are never stored.** Events carry only lengths, a typed-vs-pasted
  ratio and keyed hashes. The event metadata type has no field that can hold content, and
  unknown fields are rejected.
- **Events are uploaded.** So the server can do the counting, the daemon uploads your
  events: what happened (prompt sent, agent started, input in the agent app, focus lost...)
  and when, the project name, tool names, language, line counts, lengths and keyed hashes.
  This is a moment-by-moment timeline of your activity, which the server can see. It never
  includes prompt text, code, file paths or command lines. The server rejects any event with
  a field it doesn't know, so nothing else can be smuggled in.
- **What you write to Byte is uploaded as text.** Your answers to Byte's questions and the
  notes you write are the one thing sent word for word, so they're part of your history.
  Only you (your own signed-in devices) can read them back; they never appear in public
  stats or your public profile. Text is refused on any other kind of event.
- **Snapshot pictures are uploaded for you alone.** "Take snapshot" (in the app or the tray)
  captures the screen the pointer is on, with Hindsight's own windows out of the way, and
  keeps the picture in the `snapshots` folder of the app's data directory. On its next sync
  the daemon uploads it (a thumbnail and the full capture) so the website's dashboard can show
  it; only you, signed in, can see it, never a public page. The server keeps your newest 500.
  The snapshot event itself carries no picture, only the branch name, the abbreviated commit
  hash and how many files have uncommitted changes when the project's repo is known, so you
  can find your way back. Deleting a picture in the app deletes it on the server too, and
  leaves the snapshot in your history. Branch names are the only other text that travels, and
  only on snapshots and commits.
- **A snapshot proves its picture without showing it.** The event also carries
  `evidence_hash`, `blake3(salt || picture)` with a random 32-byte salt that stays next to the
  picture on your computer, so the server holds a commitment to the picture from the moment
  the event arrives but learns nothing about what it shows. Showing the picture and its salt
  later lets the server recompute the hash: if it matches, the dashboard marks the picture
  "verified at capture time", and a changed picture can't match. Turn off "Upload snapshot
  pictures" in Settings and only the hash travels; the pictures stay on your computer until
  you verify one from Snapshots, which uploads that one. Pictures already uploaded stay until
  you delete them. The setting goes up with your other dashboard settings.
- **Commits.** The daemon adds a `post-commit` hook to each repo the agent works in (never
  over a hook the repo already has; set `HINDSIGHT_GIT_HOOK=off` to stop it, or run
  `hindsight-daemon install-git-hook` yourself). It records the time, project, branch,
  abbreviated hash and line counts, including how many of the added lines you typed. To
  tell, the hook reads the commit's added lines on your computer and compares their keyed
  hashes with those of the lines you typed (file names only to skip lockfiles); the lines,
  hashes and names are never stored or uploaded, only the two counts. Commit messages are
  never read.
  Commits made from inside Claude Code, OpenCode, Codex, Cursor's agent or Antigravity's agent
  are marked as the agent's and don't count as you being there.
- **Failed tool calls and interrupts.** A tool call that failed is recorded as a tool call
  with a yes/no for "failed" (and for "aborted", when Claude Code says so), never the error
  or its output. When you stop the agent, the run's end records that it was stopped, from
  the transcript entry Claude Code writes (`[Request interrupted by user]`), and when; nothing
  else in it is read. The dashboard counts the failures you steered through from these.
- **Tokens.** When a Claude Code run finishes, the daemon reads the session transcript for
  its token counts and model id only, to show what the agent would cost at API prices.
  OpenCode keeps no transcript file: its plugin counts the run's tokens itself and sends the
  same numbers and model id, nothing else. Codex reports each model request's token counts
  to its hooks, and the daemon adds them up for the run; it doesn't read Codex's transcript.
  When you stop Codex, its `Interrupt` hook records that the run was stopped. Cursor puts
  the turn's token counts on its `stop` hook, with whether you stopped it. For Antigravity,
  the daemon reads the conversation's transcript for each model response's token counts and
  model id, and for when you sent each prompt.
- **Cursor's agent and Tab.** Cursor's hooks record its agent like Claude Code's (prompt
  length and keyed hash, tool calls, edited line counts, the run's tokens), never the
  account email Cursor adds to every hook. A Tab completion you accept records nothing on
  its own: its lines' keyed hashes go to the local table of AI-written lines, so they count
  as the AI's in "how much you kept" and never as typed.
- **Antigravity's agent.** Its hooks record tool calls and edited line counts. Antigravity has
  no prompt hook, so the prompts you sent (length and keyed hash) and the run's tokens come
  from the conversation's transcript, of which only the step types, times, token counts and
  model id are read. Stopping the agent runs no hook, so a stopped run is recorded as stopped
  when the next one starts. A subagent's work counts toward the run that started it.
- **Zed's agent is read from its saved threads.** The agent built into Zed's agent panel has
  no hooks, so while the daemon runs it reads the threads Zed saves (read-only, and only when
  the file changes) and records the same things as the hooks: each prompt's length and keyed
  hash, each tool call's name and line counts, and each run's tokens and model id. Nothing
  from a thread is stored. See [`adapters/zed`](adapters/zed/README.md#zeds-agent).
- **Lines you typed stay on your computer.** The editor extensions send the text of lines you
  typed to the daemon on your computer, which keeps only their keyed hashes, in a local-only
  table, until a commit claims them (60 days at most). The text is never stored, and nothing
  about these lines is uploaded except the count on each commit.
- **Kept AI code: only the counts travel.** Keyed hashes of the lines the agent adds are kept
  in a local-only table, with each project's repo location. A week later the daemon checks
  whether those lines are still in the repo. The hashes and repo locations never leave your
  computer; only the result does: per project and hour, how many lines were checked and how
  many were kept.
- **Day summaries use your own Claude.** Once a day the daemon can run `claude -p` (your
  Claude Code, your account) with a finished day's numbers, project names and your notes to
  get a one-line summary. Turn it off in Settings. Those runs record nothing.
- **Everything on the dashboard is on the server.** Besides the events, each sync uploads
  the kept-code counts, the day summaries and your dashboard settings (plan cost, summaries
  on or off, picture uploads on or off) when they change. The server rolls up each of your computers' days from its
  events, and every dashboard adds in the others', so all your computers show the same
  prompts, tokens, commits, languages, timeline and notes. Like your check-ins, only your
  own devices can read any of it back.
- **The editor extension counts keystrokes, not keys.** It sends the daemon how many
  keystrokes changed a file (and how many of them deleted: Backspace, Delete), the file's
  path and which editor it is (VS Code, Cursor...).
  The daemon names the project and language from the path, then keeps only a keyed hash of
  it. See
  [`adapters/vscode`](adapters/vscode/README.md) and [`adapters/zed`](adapters/zed/README.md).
- **Presence is a timer, not a keylogger.** Every 5 seconds the daemon asks the OS how long
  it has been since the last keyboard or mouse input, and whether the focused app is one of
  your agent apps (terminals, editors, Claude, OpenCode). The app name is compared
  against that list and thrown away. Only the yes/no answer, the idle duration and, for an
  agent app, its name from a fixed list (`VS Code`, `Zed`, `Terminal`...) are kept, so the
  dashboard can say where your time went. Never which keys, which window or what is on
  screen, and never the name of any other app. It is what lets reading the agent's output count as
  effort, and it can't be turned off: a prompt only counts when there was input in the agent
  app within 25 seconds of it. Set `HINDSIGHT_AGENT_APPS=code,windowsterminal,...` to
  replace the app list. Run `hindsight-daemon presence` to watch what it sees, live, without
  recording anything.
- **Presence on Linux** depends on the desktop. X11 sessions, KDE Plasma, Sway and Hyprland
  report both the idle time and the focused app (on KDE under Wayland, through a small KWin
  script the daemon loads). GNOME reports the idle time, but only tells apps which window
  is focused after `gsettings set org.gnome.shell introspect true`; until then, input in any
  app counts. Other Wayland desktops report the idle time if they support
  `ext-idle-notify-v1`; on one that doesn't, nothing is recorded, so prompts don't count.
- Events are sealed into a blake3 hash chain (`blake3(prev_hash || canonical_json(events))`).
  The server only accepts a batch that links onto the one before it and matches its hash,
  and stamps each with its own clock, so uploaded history can't be rewritten. The server's
  upload receipts travel back up as events too: the time the server issued one and its keyed
  hash, nothing else.

## Architecture

```
  Claude Code hooks ─┐
  Codex hooks        ┤
  Cursor hooks       ┤
  Antigravity hooks  ┤
  OpenCode plugin    ┤
  Zed agent threads  ┤
  VS Code extension  ┼─▶  hindsight-daemon  (one small Rust binary)
  WakaTime (legacy) ─┘     │  SQLite: events + hash-chained batches
                           │  local API on 127.0.0.1 (token file)
        Byte popup, tray   │
  apps/desktop (Tauri) ◀───┤
                           │  every minute: new hash-chained event batches
                           ▼
                    hindsight-server  (axum + Postgres)
                      ├─ Hack Club Auth login, device-code login for daemons
                      ├─ /api/v1/batches (verify chain, store events, compute time)
                      ├─ /api/v1/extras (kept-code counts, day summaries, settings)
                      ├─ /api/v1/history (per-day time, kept code, summaries)
                      ├─ /api/v1/rollups (your other devices' days for the dashboard)
                      ├─ /api/v1/recap, /api/v1/users/{name}/stats (WakaTime-shaped)
                      └─ /ws live dashboard updates
```

| Path                       | What it is                                                                 |
| -------------------------- | -------------------------------------------------------------------------- |
| `crates/hindsight-core`    | Event schema, privacy helpers, hash chain, attention windows, API types    |
| `crates/hindsight-daemon`  | Local collector and CLI: `run`, `emit`, `status`, `login`, `connect`       |
| `crates/hindsight-server`  | Central API, migrations, Hack Club Auth                                    |
| `apps/desktop`             | Tauri v2 + SvelteKit: tray, Byte popup, recap                              |
| `adapters/claude-code`     | Hook config and install guide for Claude Code                              |
| `adapters/codex`           | Hook config and install guide for Codex (CLI, desktop app, VS Code)        |
| `adapters/cursor`          | Hook config and install guide for Cursor's agent and Tab                   |
| `adapters/antigravity`     | Hook config and install guide for Antigravity's agent (app, IDE, `agy` CLI) |
| `adapters/opencode`        | Plugin and install guide for OpenCode                                      |
| `adapters/vscode`          | VS Code extension: edits and diff reviews                                  |
| `adapters/zed`             | Zed extension: edits, through the daemon's `lsp` language server           |

## Install

Beta testers: get the installer and follow [INSTALL.md](INSTALL.md). It runs the daemon in
the background, starts Hindsight at login, and connects Claude Code, Codex, OpenCode, VS Code,
Cursor and Antigravity. To build the installer yourself: `node scripts/build-installer.mjs`.

## Run it locally

Prerequisites: Rust (stable, installed by `rust-toolchain.toml`), Node 20+, Docker.

```sh
# 1. Postgres
docker compose up -d

# 2. Server (applies migrations on startup)
cp .env.example .env            # then fill in the Hack Club Auth values, see below
cargo run -p hindsight-server   # http://localhost:8080  (GET /health)

# 3. Daemon
cargo run -p hindsight-daemon -- run          # local API on 127.0.0.1:5292
cargo run -p hindsight-daemon -- login        # link this device (device-code flow)
cargo run -p hindsight-daemon -- status

# 4. Desktop app (tray icon, Byte popup, recap)
cd apps/desktop
npm install
npm run tauri dev
```

Then install the [Claude Code adapter](adapters/claude-code/README.md) (or the
[Codex hooks](adapters/codex/README.md), the [Cursor hooks](adapters/cursor/README.md), the [Antigravity hooks](adapters/antigravity/README.md), or the [OpenCode plugin](adapters/opencode/README.md)) so your prompts and tool use reach the daemon
(Zed's own agent needs nothing: the daemon reads its threads), and the [VS Code extension](adapters/vscode/README.md) or the
[Zed extension](adapters/zed/README.md) so your own edits (and, in VS Code, diff reviews) count.

### Hack Club Auth

Create an app in the Hack Club Auth developer apps page, set its redirect URI to
`http://localhost:8080/auth/callback`, and put the client id and secret in `.env`
(`HCA_CLIENT_ID`, `HCA_CLIENT_SECRET`). Hindsight requests the scopes
`openid profile slack_id verification_status`.

Without an app you can still develop against the server by creating a user and approving a
pending device code by hand:

```sh
docker compose exec postgres psql -U hindsight -d hindsight -c \
  "INSERT INTO users (hca_id, username, public_profile) VALUES ('ident!dev', 'dev', true);
   UPDATE device_codes SET status = 'approved',
          user_id = (SELECT id FROM users WHERE username = 'dev')
   WHERE status = 'pending';"
```

### WakaTime / Hackatime editor plugins (legacy)

Prefer the [VS Code extension](adapters/vscode/README.md). The WakaTime endpoint stays for
other editors for now, but heartbeats only say a file was saved or touched, not how much you
typed, and `~/.wakatime.cfg` holds one `api_url`, so pointing it here stops your real
WakaTime / Hackatime tracking. To use it anyway:

```ini
[settings]
api_url = http://127.0.0.1:5292/api
api_key = <contents of the daemon's local-token file>
```

`hindsight-daemon status` prints the data directory that holds `local-token`.

### Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace      # set DATABASE_URL to also run the Postgres integration test
```

## Deploy

[`deploy/`](deploy/README.md) has a Docker Compose stack (server, Postgres, daily backups)
and a step-by-step guide for running it with Portainer behind HTTPS. The server image is
built by GitHub Actions and published to ghcr.io.

## Status

This is the initial scaffold. Working: the event schema, hash chain, attention crediting, the
daemon (collector, local API, legacy WakaTime heartbeats, sync, login), the server
(migrations, device login, sync, stats, WebSocket), the Claude Code hooks, the VS Code
extension, and the tray/Byte/dashboard app with history, languages, tools, steering, kept AI
code, token cost, commits and day summaries. Byte's questions fit what the agent is doing
(editing, running commands, exploring or delegating), judged from its tool names alone.
Still to do:
evidence uploads and submissions, per-language and per-editor breakdowns in public stats,
a first-run setup (sign-in still happens in a terminal), signed installers, and more
adapters.
