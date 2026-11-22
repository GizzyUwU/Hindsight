# Installing Hindsight

Hindsight is in beta. The installer sets up everything on your computer; signing in to the
server is still a manual step (below).

## Install

**Windows**: run `Hindsight_<version>_x64-setup.exe`. It installs for your user only (no
admin needed) into `%LOCALAPPDATA%\Hindsight`. The installer isn't signed yet, so Windows
SmartScreen may warn you: click **More info**, then **Run anyway**.

**macOS**: open the `.dmg` and drag Hindsight into Applications. The app isn't notarized
yet: the first time, right-click it in Applications and choose **Open**.

**Linux** (Debian, Ubuntu): `sudo apt install ./Hindsight_<version>_amd64.deb`.

When it's done, Hindsight opens its dashboard and puts Byte the cat in your tray (the menu
bar on macOS). Closing the window keeps it running in the tray.

## What the installer sets up

- **The tracker runs in the background.** The app starts the Hindsight daemon (the part that
  records and syncs) with no window, and starts it again if it stops. Quitting from the tray
  closes the app but leaves the daemon recording; it stops when you log out.
- **It starts when you log in**, straight into the tray. Turn that off with **Start at login**
  in the tray menu.
- **Your tools are connected**, if you have them:
  - **Claude Code**: hooks are added to `~/.claude/settings.json`. The file as it was before
    is kept next to it as `settings.json.before-hindsight`.
  - **OpenCode**: the plugin is put in `~/.config/opencode/plugins/hindsight`.
  - **VS Code and Cursor**: the Hindsight extension is installed.

  The app checks again at every start, so a tool you install later gets connected then
  (restart Hindsight, or log out and back in). Restart Claude Code, OpenCode or your editor
  once after installing so it picks the changes up.

The installer doesn't add Hindsight to your `PATH`. The dashboard's Settings page shows the
full command for the daemon when you need it.

## Sign in

Until you sign in, time is counted on your computer only. To sync it, open a terminal and
run the daemon's `login` with the server address you were given:

```powershell
# Windows (PowerShell)
& "$env:LOCALAPPDATA\Hindsight\hindsight-daemon.exe" login --server https://<server>
```

```sh
# macOS
/Applications/Hindsight.app/Contents/MacOS/hindsight-daemon login --server https://<server>
# Linux
hindsight-daemon login --server https://<server>
```

A browser opens to approve the device. After that the daemon syncs every minute.

## Check it works

- Send Claude Code a prompt, then open the dashboard: **Settings → Connections** should show
  Claude Code as connected, and Today should start counting.
- Run the daemon's `status` (same path as `login` above) to see events arriving.

Logs are in the data directory (`%LOCALAPPDATA%\hackclub\hindsight\data` on Windows,
`~/Library/Application Support/org.hackclub.hindsight` on macOS,
`~/.local/share/hindsight` on Linux):

- `daemon.log`: what the background daemon did
- `connect.log`: what was connected at the last start
- `emit.log`: problems recording a Claude Code or OpenCode event

## Uninstall

**Windows**: *Settings → Apps → Installed apps → Hindsight → Uninstall*. It stops Hindsight,
removes it from login, and takes the Claude Code hooks, the OpenCode plugin and the editor
extension out again. Your recorded history and device login stay in the data directory,
unless you tick **Delete the application data**.

**macOS and Linux**: first run the daemon's `disconnect` (same path as `login` above), so
Claude Code isn't left calling a daemon that's gone. Then turn off **Start at login** in the
tray, quit Hindsight, and delete the app (macOS) or `sudo apt remove hindsight` (Linux).

Each repo Hindsight saw you commit in has a small `post-commit` hook. It does nothing once
Hindsight is gone; delete `.git/hooks/post-commit` to remove it.

---

## Building the installer

You need Rust, Node 20+ and, on Linux, Tauri's system libraries (the list is in
[`.github/workflows/ci.yml`](.github/workflows/ci.yml)). From the repo root:

```sh
node scripts/build-installer.mjs
```

It builds the daemon and the VS Code extension, then the app and its installer for this OS:
`target/release/bundle/nsis/*.exe` on Windows, `bundle/dmg/*.dmg` on macOS,
`bundle/deb/*.deb` on Linux. Anything you add is passed to `tauri build` (for example
`--bundles msi`). Linux has no AppImage: it runs from a different temporary path each
time, which would break the tool hooks.

The **Installers** workflow in GitHub Actions builds all three. Run it from the Actions
tab, or push a `v*` tag, and download them from the run's artifacts.

How the pieces fit:

- `apps/desktop/src-tauri/tauri.installer.conf.json` adds the daemon (as a Tauri
  `externalBin`, so it's installed next to the app) and the extension package to the bundle.
  It's a separate file because those are build outputs: `tauri dev` and `cargo build` don't
  need them.
- `apps/desktop/src-tauri/windows/hooks.nsh` stops the app and the daemon before the Windows
  installer replaces or removes their files. It runs `hindsight-daemon connect` after
  installing, and `disconnect` when uninstalling.
- `apps/desktop/src-tauri/src/supervisor.rs` runs the daemon in the background, sets up
  start at login, and runs `connect` at every start. It does this only in an installed
  build, so `tauri dev` never registers `target/debug` or rewrites your Claude Code hooks.
- `hindsight-daemon connect` / `disconnect` are in
  `crates/hindsight-daemon/src/connect.rs`. You can run them yourself with a `cargo
  install`ed daemon too.
