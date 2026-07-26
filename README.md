# Mogo's Stat

**An intelligent disk usage analyzer for Windows.** Mogo's Stat doesn't just show
you what's taking up space, it tells you *what* you can safely delete, *why*,
and *what happens if you do*.

> **Status: feature complete, not yet battle-tested.** Scanning (NTFS MFT fast
> path when elevated, parallel walk otherwise), app-aware recommendations,
> quarantine-backed cleanup with one-click categories, duplicate detection,
> age analysis, disk trending with low-space alerts, and CSV/JSON/HTML export.
> Every deletion goes through quarantine first; unrecognised files are always
> kept.

![Treemap colored by risk](docs/img/treemap.png)

| Overview | Quick clean | Trending |
|---|---|---|
| ![Overview](docs/img/overview.png) | ![Quick clean](docs/img/quickclean.png) | ![Trending](docs/img/trending.png) |

## Installing

Download the `.msi` from the [latest release](https://github.com/sergiugogo/MogosStat/releases)
and run it. `SHA256SUMS.txt` is published alongside it if you want to verify the
download first.

Windows will show a **"Windows protected your PC"** warning, because the
installer is not yet Authenticode-signed: click **More info**, then **Run
anyway**. Code signing certificates now require hardware-backed keys and a
yearly renewal, so signing is planned rather than skipped, and the checksum file
is there in the meantime.

## Why another disk analyzer?

WinDirStat, WizTree and TreeSize show you thousands of folders with no context.
Users either delete nothing (and run out of space) or delete the wrong thing
(and break something). Mogo's Stat adds an **app-aware intelligence layer**: a
maintained database of application profiles that maps paths to the apps that
own them and classifies each as *safe*, *review first*, or *keep*, with a
plain-English explanation, the consequences of deletion, and how the files
regenerate.

## Core principles

1. **Never delete without understanding.** Every recommendation explains itself.
2. **Never delete without a safety net.** Every deletion goes through quarantine.
3. **Allowlist, not blocklist.** Unrecognised files default to *keep*, never *safe*.
4. **Speed matters.** MFT reads for full drives, a parallel walk for subtrees.
5. **Community-driven intelligence.** Profiles are YAML, reviewable, and testable.

## Safety and security

The engine is built so that the dangerous operation is hard to reach by
accident, and so that a compromise of one part does not become a compromise of
your disk. [docs/SAFETY.md](docs/SAFETY.md) is the full policy; the short
version:

- **Nothing is deleted outright.** Cleaning renames paths into a per-volume
  quarantine. Permanent removal happens only on explicit purge or after a grace
  period, and restore never overwrites a file that reappeared.
- **A structural guard, not a checklist.** `cleaner/forbidden.rs` runs on every
  cleanup with no bypass, canonicalizes paths first so `..` traversal and 8.3
  short names cannot walk around it, and refuses reparse points outright.
- **Quarantine is not world-readable.** A volume root's default ACEs grant every
  authenticated user modify on anything created below it, so the quarantine root
  is created with an explicit non-inheriting DACL and refuses a pre-existing
  directory owned by anyone else.
- **Profile updates are signed.** A profile decides what counts as *safe*, so it
  is a deletion policy. Updates require HTTPS, a valid Ed25519 signature over
  the index, and a matching SHA-256 per file. Builds without a configured key
  refuse to update rather than accepting unverified profiles.

## Project layout

```
crates/mogos-stat-core/   The engine: scanner, profile matcher, classifier. No GUI deps.
crates/mogos-stat-cli/    CLI harness: scan, list profiles, sign profile updates.
src-tauri/                Tauri v2 desktop shell (IPC commands, embedded profiles).
src/                      React + TypeScript frontend (treemap, tables, detail panel).
profiles/                 The app profile database (YAML, one file per app).
docs/                     Architecture, profile format, safety policy, release guide.
```

## Building

Prerequisites: Rust (stable), Node.js 20+, and the
[Tauri v2 Windows prerequisites](https://tauri.app/start/prerequisites/) (WebView2, MSVC).

```powershell
npm install          # frontend dependencies
npm run tauri dev    # run the desktop app (debug)
npm run tauri build  # produce the MSI installer

# Engine only, no GUI needed:
cargo test -p mogos-stat-core
cargo run -p mogos-stat-cli --release -- scan C:\Users\you\AppData\Local
cargo run -p mogos-stat-cli --release -- profiles
```

A debug build loads the frontend from the Vite dev server, so use
`npm run tauri dev` rather than running the binary directly.

## The CLI

The engine is fully usable from the terminal, which is also how it is tested:

```
mogostat scan <path> [--top N] [--json] [--profiles <dir>] [--follow-links] [--no-mft]
mogostat profiles [--profiles <dir>]
mogostat keygen
mogostat sign-index --base-url <https url> [--out <file>]
```

`scan` prints a classification summary (safe / review / keep / unknown bytes),
per-app recommendations sorted by recoverable size, and the largest files.
`--json` emits the full structured report. The path argument accepts `%VAR%`
environment references (e.g. `mogostat scan %LOCALAPPDATA%`). `keygen` and
`sign-index` are the publishing side of signed profile updates, documented in
[docs/RELEASING.md](docs/RELEASING.md).

## Testing

```powershell
cargo test --workspace              # engine unit tests, end-to-end scan test,
                                    # signed-update round trip, profile validation
cargo clippy --workspace --all-targets -- -D warnings
npm test                            # treemap layout, formatting, palette tests
npm run build                        # typecheck + production bundle
```

The profile validation tests enforce the safety policy mechanically: every
`safe` rule must document consequences and regeneration, and no `safe` rule may
target a forbidden system location.

## Contributing app profiles

The profile database is the highest-value asset in Mogo's Stat. See
[docs/PROFILE_FORMAT.md](docs/PROFILE_FORMAT.md) for the schema and
[docs/SAFETY.md](docs/SAFETY.md) for the evidence required (`verified` rules
need an official source or tested confirmation; unrecognised paths are always
kept).

## License

MIT
