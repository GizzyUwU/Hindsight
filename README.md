# Hindsight

An open-source time tracker for [Hack Club](https://hackclub.com) that counts **both hand
coding and AI-assisted work**, and only while *you* are paying attention.

A small desktop mascot, **Byte** (a cat), pops up now and then while your AI agent is running
and asks one short question. Answering proves you are still there, and keeps the clock running.
Walk away and the clock stops, however long the agent keeps going.

Licensed under the [GNU AGPLv3](LICENSE).

## How time is counted

Every *human signal* (a prompt, editor activity, a diff review, answering Byte, browser
research, a commit, or keyboard/mouse input while your agent's app is the focused window)
opens or extends an **attention window** of 90 seconds. Switching to another app or
minimizing the agent closes the window immediately.

- **Human time**: the time between consecutive human signals, as long as the gap is within
  the window and you didn't switch away in between.
- **AI-assisted time**: agent run time that falls *inside* an open window.
- **One agent at a time**: nobody reviews two agents at once. When runs overlap, only the
  session you prompted most recently is credited; the other one's overlap counts as
  agent time with no attention.
- **Effort** is human time plus AI-assisted time. **Agent running with no attention** is the rest
  of the agent's run time, and **total time** is the two added together.
- Agent time outside any window earns nothing. A run that never reports "finished" (for
  example you interrupted Claude Code) is closed at your next prompt or shortly after the
  agent's last activity.

The exact rules, with tests for overlapping windows, idle gaps and agents that outlive the
window, live in [`crates/hindsight-core/src/attention.rs`](crates/hindsight-core/src/attention.rs).

## Privacy

- **Prompt text and code are never stored.** Events carry only lengths, a typed-vs-pasted
  ratio and keyed hashes. The event metadata type has no field that can hold content, and
  unknown fields are rejected.
- **Raw events never leave your computer.** The daemon syncs only per-minute totals and the
  latest hash-chain head to the server.
- **No screen capture.** "Add snapshot" is a manual marker, nothing more.
- **Presence is a timer, not a keylogger.** Every 5 seconds the daemon asks the OS how long
  it has been since the last keyboard or mouse input, and whether the focused app is one of
  your agent apps (terminals, editors, Claude; Windows and macOS). The app name is compared
  against that list and thrown away. Only the yes/no answer and the idle duration are used,
  never which keys or what is on screen. It is what lets reading the agent's output count as
  effort. Set `HINDSIGHT_AGENT_APPS=code,windowsterminal,...` to replace the app list, or
  `HINDSIGHT_PRESENCE=off` to turn presence off.
- Events are sealed into a blake3 hash chain (`blake3(prev_hash || canonical_json(events))`),
  so the server can tell whether history was rewritten after the fact.

## Architecture

```
  Claude Code hooks ─┐
  WakaTime/Hackatime ┼─▶  hindsight-daemon  (one small Rust binary)
  editor plugins    ─┘     │  SQLite: events + hash-chained batches
                           │  local API on 127.0.0.1 (token file)
        Byte popup, tray   │
  apps/desktop (Tauri) ◀───┤
                           │  every ~5 min: per-minute totals + chain head
                           ▼
                    hindsight-server  (axum + Postgres)
                      ├─ Hack Club Auth login, device-code login for daemons
                      ├─ /api/v1/sync, /api/v1/users/{name}/stats (WakaTime-shaped)
                      └─ /ws live dashboard updates
```

| Path                       | What it is                                                                 |
| -------------------------- | -------------------------------------------------------------------------- |
| `crates/hindsight-core`    | Event schema, privacy helpers, hash chain, attention windows, API types    |
| `crates/hindsight-daemon`  | Local collector and CLI: `run`, `emit`, `status`, `login`                  |
| `crates/hindsight-server`  | Central API, migrations, Hack Club Auth                                    |
| `apps/desktop`             | Tauri v2 + SvelteKit: tray, Byte popup, recap                              |
| `adapters/claude-code`     | Hook config and install guide for Claude Code                              |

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

Then install the [Claude Code adapter](adapters/claude-code/README.md) so your prompts and tool
use reach the daemon.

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

### WakaTime / Hackatime editor plugins

Point an existing plugin at the daemon in `~/.wakatime.cfg`:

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

## Status

This is the initial scaffold. Working: the event schema, hash chain, attention crediting, the
daemon (collector, local API, WakaTime heartbeats, sync, login), the server (migrations, device
login, sync, stats, WebSocket), the Claude Code hooks, and the tray/Byte/recap app. Still to do:
evidence uploads and submissions, per-language and per-editor breakdowns in stats, focus
tracking on Linux, a real question bank for Byte, packaging and auto-start, and more adapters.
