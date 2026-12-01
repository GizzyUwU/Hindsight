# Development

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

# 4. Desktop app (tray, Byte, dashboard, setup)
cd apps/desktop
npm install
npm run tauri dev
```

A `tauri dev` build never starts the daemon on its own, registers itself at login, rewrites
your tools' hooks or updates itself: run the daemon yourself (step 3). Setup's tools step
connects them through an installed daemon, if there is one, so hooks never point at
`target/debug`.

The website's dashboard is drawn by the server from the files in `website/`; a debug server
reads them from disk on every request, so edits show up on reload.

Then install the [Claude Code adapter](../adapters/claude-code/README.md) (or the
[Codex hooks](../adapters/codex/README.md), the [Cursor hooks](../adapters/cursor/README.md), the [Antigravity hooks](../adapters/antigravity/README.md), or the [OpenCode plugin](../adapters/opencode/README.md)) so your prompts and tool use reach the daemon
(Zed's own agent needs nothing: the daemon reads its threads), and the [VS Code extension](../adapters/vscode/README.md) or the
[Zed extension](../adapters/zed/README.md) so your own edits (and, in VS Code, diff reviews) count.

### Hack Club Auth

Create an app in the Hack Club Auth developer apps page, set its redirect URI to
`http://localhost:8080/auth/callback`, and put the client id and secret in `.env`
(`HCA_CLIENT_ID`, `HCA_CLIENT_SECRET`). Hindsight requests the scopes
`openid profile email slack_id verification_status`, so the app must be allowed `email`.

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

Prefer the [VS Code extension](../adapters/vscode/README.md). The WakaTime endpoint stays for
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
(cd apps/desktop && npm ci && npm run build)   # the app embeds its frontend at compile time
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace      # set DATABASE_URL to also run the Postgres integration test
```

To build the installer, see [INSTALL.md](../INSTALL.md#building-the-installer); to cut a
release, [RELEASING.md](../RELEASING.md).

## Deploy

[`deploy/`](../deploy/README.md) has a Docker Compose stack (server, Postgres, daily backups)
and a step-by-step guide for running it with Portainer behind HTTPS. The server image is
built by GitHub Actions and published to ghcr.io.

