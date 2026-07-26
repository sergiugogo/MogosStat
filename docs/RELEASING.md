# Releasing Mogo's Stat

## Cutting a release

1. Bump the version in `src-tauri/tauri.conf.json`, `package.json`, and the
   workspace `Cargo.toml`; update `CHANGELOG.md`.
2. Commit, tag, push:

   ```powershell
   git tag v0.5.0
   git push origin main --tags
   ```

3. The `Release` workflow builds the MSI on `windows-latest`, runs the full
   test suite, and attaches the installer to a draft GitHub release. Review
   and publish the draft.

Local equivalent: `npm run tauri build` produces the MSI under
`target/release/bundle/msi/`.

## Release signing

There are two unrelated signatures in this project. Only the first is set up.

| | Protects | Status |
| --- | --- | --- |
| **Profile update signing** (Ed25519, self-managed) | Users, from a hostile profile server telling the app that some path is safe to delete | Enabled. Needs the `MOGOSTAT_PROFILE_PUBKEY` repository secret. |
| **Authenticode** (a purchased certificate) | Users, from a tampered installer, and removes the SmartScreen warning | Not set up. The MSI ships unsigned. |

### Why the MSI is unsigned

Not an oversight. CA/Browser Forum ballot CSC-13 requires every code signing
private key, OV as well as EV, to sit on FIPS 140-2 Level 2 hardware, so a
newly issued certificate has no exportable PFX to hand a CI runner. Certificate
validity also dropped to about 15 months in March 2026, making it a yearly
renewal.

The consequence for users is a "Windows protected your PC" dialog on install,
cleared with More info then Run anyway. The app itself is unaffected.

### Wiring it up later

Signing has to go through the provider's own tool rather than a file, using
Tauri's `bundle.windows.signCommand` hook. The realistic options:

- **Certum OV with SimplySign**, cheapest, issued to individuals, presents the
  certificate as a cloud smart card that `signtool.exe` drives normally.
- **Azure Artifact Signing** (formerly Trusted Signing), about $10/month with a
  GitHub Action, but individual sign-up is limited to the USA and Canada; in the
  EU and UK it is organizations only.

Note that an individual certificate shows your legal name in the UAC prompt, not
the product name, and OV does not clear SmartScreen immediately: reputation
builds with download volume.

The release workflow publishes `SHA256SUMS.txt` beside the installer regardless,
so a download can be checked for tampering independently of how it arrived.

`timestampUrl` in `tauri.conf.json` is `http://`, which is correct: RFC 3161
timestamping runs over HTTP and the response is itself signed, so TLS adds
nothing there.

## Profile database updates

Users can pull updated profiles without a new app release. A profile decides
which paths are classified `safe`, and everything `safe` is offered for
one-click cleaning, so **the profile set is a deletion policy**: whoever
controls it controls what the app will delete. The update path is built
around that.

### One-time key setup

```powershell
cargo run -p mogos-stat-cli -- keygen
```

Add the **public** half as the `MOGOSTAT_PROFILE_PUBKEY` repository secret; the
release workflow compiles it into the binary.

Keep the **private** half off the repository entirely. CI never needs it: it is
used by hand, on your own machine, when you sign a profile index. Put it in a
password manager, not in a repository secret, and only add it as a secret if you
later automate profile publishing. Losing it means you can no longer publish
updates; leaking it lets anyone publish a profile set that marks arbitrary paths
safe to delete.

### Publishing an update

```powershell
$env:MOGOSTAT_PROFILE_SIGNING_KEY = "<hex private key>"
cargo run -p mogos-stat-cli -- sign-index `
  --base-url https://profiles.example.com/v1 `
  --out profile-index.json
```

That writes `profile-index.json` (one entry per profile with its SHA-256)
and `profile-index.json.sig` (a detached Ed25519 signature over the index
bytes). Upload both alongside the profile YAML files, then point the
`profile_update_url` setting at the index URL.

### What the app checks, in order

1. The URL is `https://`. Plain HTTP, `file://` and scheme-relative URLs are
   refused, for the index and for every profile URL the index names.
2. `<index_url>.sig` verifies against the build's public key, over the exact
   index bytes. There is no canonicalization step, so a re-serialized index
   does not verify even if it is semantically identical.
3. Each downloaded file matches the SHA-256 the signed index commits to.
4. Each name resolves to a single plain path component, so nothing can be
   written outside `%LOCALAPPDATA%\MogosStat\profiles`.
5. The whole layered set parses and glob-compiles before anything is written,
   so a valid-but-broken update cannot brick the engine.

Verified profiles install into `%LOCALAPPDATA%\MogosStat\profiles` and load
over the embedded set on the next launch (matching app ids win). A build with
no `MOGOSTAT_PROFILE_PUBKEY` disables the update button and refuses the
command; it does not fall back to unverified downloads.

## App auto-updates (not yet enabled)

The Tauri updater plugin requires a signing keypair and a hosted update
manifest. When the project is ready: generate keys with
`npm run tauri signer generate`, keep the private key OUT of the repository
(CI secret), add `tauri-plugin-updater` with the public key in
`tauri.conf.json`, and extend the release workflow to emit `latest.json`.
Until then, releases are installed manually from GitHub.
