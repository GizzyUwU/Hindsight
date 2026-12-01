# Releasing Hindsight

Antivirus programs and SmartScreen trust an app they've seen before, from a publisher they've
seen before. Every release goes out the same way so that trust builds up instead of starting
over.

## Once

- **Update signing key.** Installed apps update themselves (`apps/desktop/src-tauri/src/updates.rs`)
  and only install what this key signed; its public half is `plugins.updater.pubkey` in
  `tauri.conf.json`. Add the private key file (`~/.tauri/hindsight-updater.key`) to the repo as
  the Actions secret `TAURI_SIGNING_PRIVATE_KEY`:
  `gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/hindsight-updater.key`. Keep a copy
  somewhere safe: without it no installed app can be updated again, short of everyone
  reinstalling. A new key goes out with `npx tauri signer generate -w <file>` and a new
  `pubkey`, and only apps installed after that release accept updates signed with it.
- **VirusTotal key.** Make a free account at virustotal.com, copy the API key from your
  profile, and add it to the repo as the Actions secret `VT_API_KEY`. Without it the release
  job skips the scan.
- **winget token.** For submitting to winget: a GitHub token (classic) with the `public_repo`
  scope, and `winget install wingetcreate`.

## Every release

1. **Bump the version** in `Cargo.toml` (`workspace.package`), `apps/desktop/package.json` and
   `apps/desktop/src-tauri/tauri.conf.json`. Commit.
2. **Tag and push:** `git tag v0.2.0 && git push origin v0.2.0`. The Installers workflow builds
   the Windows, macOS and Linux installers and opens a **draft** release with them, the macOS
   updates and `latest.json`, `SHA256SUMS.txt`, and notes with a "which file do I need" table,
   the checksums and a VirusTotal link for each installer. `scripts/release-names.mjs` gives
   the files their names (`Hindsight-0.2.0-Windows-Setup.exe` and so on).
3. **Check the VirusTotal links** (the scans finish a few minutes after the job). If an engine
   flags a file:
   - Microsoft Defender: submit the file at
     <https://www.microsoft.com/en-us/wdsi/filesubmission> as a software developer, "incorrectly
     detected", with the release link. It's usually cleared in a day or two.
   - Any other engine: each vendor has a false-positive form; VirusTotal's docs list them.
   Wait for Defender at least to clear before publishing: winget's checks run it too.
4. **Write what's new** at the top of the draft's notes, where the comment says: for people,
   not a commit list.
5. **Publish the draft** on GitHub. The download links in the manifests only work from now, and
   installed apps pick the update up within six hours (they read `latest.json` from the newest
   published release), install it once no window is open and start again in the tray.
6. **Submit to winget.** Download the `winget-manifests` artifact from the workflow run, then:
   ```powershell
   winget validate --manifest .\manifests\m\mixid_mbb\Hindsight\0.2.0
   wingetcreate submit --token <token> .\manifests\m\mixid_mbb\Hindsight\0.2.0
   ```
   That opens a pull request to microsoft/winget-pkgs from your fork. Their bot scans the
   installer; a reviewer merges it, after which `winget install mixid_mbb.Hindsight` works.

## Publisher

The installer, both exes and the winget manifests name the publisher **mixid_mbb**
(`bundle.publisher` in `tauri.conf.json`, `CompanyName` in `crates/hindsight-daemon/build.rs`,
`scripts/winget-manifests.mjs`). Keep them the same everywhere.
