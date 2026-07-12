# Releasing DiskSight

## Cutting a release

1. Bump the version in `src-tauri/tauri.conf.json`, `package.json`, and the
   workspace `Cargo.toml`; update `CHANGELOG.md`.
2. Commit, tag, push:

   ```powershell
   git tag v0.4.0
   git push origin master --tags
   ```

3. The `Release` workflow builds the MSI on `windows-latest`, runs the full
   test suite, and attaches the installer to a draft GitHub release. Review
   and publish the draft.

Local equivalent: `npm run tauri build` produces the MSI under
`target/release/bundle/msi/`.

## Profile database updates

Users can pull updated profiles without a new app release: the app fetches
a JSON index (`[{ "name": "chrome.yaml", "url": "https://..." }, ...]`) from
the URL stored in the `profile_update_url` setting, validates that the whole
layered set parses and compiles BEFORE writing anything, and installs into
`%LOCALAPPDATA%\DiskSight\profiles` (loaded over the embedded set on the
next launch, matching app ids win). Point the setting at a raw GitHub URL of
an `index.json` in this repository once profiles are hosted.

## App auto-updates (not yet enabled)

The Tauri updater plugin requires a signing keypair and a hosted update
manifest. When the project is ready: generate keys with
`npm run tauri signer generate`, keep the private key OUT of the repository
(CI secret), add `tauri-plugin-updater` with the public key in
`tauri.conf.json`, and extend the release workflow to emit `latest.json`.
Until then, releases are installed manually from GitHub.
