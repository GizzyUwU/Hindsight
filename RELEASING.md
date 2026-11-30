# Releasing Hindsight

Antivirus programs and SmartScreen trust an app they've seen before, from a publisher they've
seen before. Every release goes out the same way so that trust builds up instead of starting
over.

## Once

- **VirusTotal key.** Make a free account at virustotal.com, copy the API key from your
  profile, and add it to the repo as the Actions secret `VT_API_KEY`. Without it the release
  job skips the scan.
- **winget token.** For submitting to winget: a GitHub token (classic) with the `public_repo`
  scope, and `winget install wingetcreate`.

## Every release

1. **Bump the version** in `Cargo.toml` (`workspace.package`), `apps/desktop/package.json` and
   `apps/desktop/src-tauri/tauri.conf.json`. Commit.
2. **Tag and push:** `git tag v0.2.0 && git push origin v0.2.0`. The Installers workflow builds
   the Windows, macOS and Linux installers and opens a **draft** release with them,
   `SHA256SUMS.txt`, the checksums in the notes and a VirusTotal link for each file.
3. **Check the VirusTotal links** (the scans finish a few minutes after the job). If an engine
   flags a file:
   - Microsoft Defender: submit the file at
     <https://www.microsoft.com/en-us/wdsi/filesubmission> as a software developer, "incorrectly
     detected", with the release link. It's usually cleared in a day or two.
   - Any other engine: each vendor has a false-positive form; VirusTotal's docs list them.
   Wait for Defender at least to clear before publishing: winget's checks run it too.
4. **Publish the draft** on GitHub. The download links in the manifests only work from now.
5. **Submit to winget.** Download the `winget-manifests` artifact from the workflow run, then:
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
