# DiskSight

**An intelligent disk usage analyzer for Windows.** DiskSight doesn't just show
you what's taking up space, it tells you *what* you can safely delete, *why*,
and *what happens if you do*.

> **Status: feature complete across the four planned phases.** Scanning
> (MFT fast path when elevated, parallel walk otherwise), app-aware
> recommendations, quarantine-backed cleanup with Quick Clean, duplicate
> finding, age analysis, disk trending with low-space alerts, and
> CSV/JSON/HTML export. Every deletion goes through quarantine first;
> unknown files are always kept.

![Treemap colored by risk](docs/img/treemap.png)

| Age heatmap | Quick Clean | Trending |
|---|---|---|
| ![Age](docs/img/treemap-age.png) | ![Quick Clean](docs/img/quickclean.png) | ![Trending](docs/img/trending.png) |

## Why another disk analyzer?

WinDirStat, WizTree and TreeSize show you thousands of folders with no context.
Users either delete nothing (and run out of space) or delete the wrong thing
(and break something). DiskSight adds an **app-aware intelligence layer**: a
community-maintained database of application profiles that maps paths to apps
and classifies them as *safe*, *review first*, or *keep*, each with a plain-
English explanation, the consequences of deletion, and how the files regenerate.

## Core principles

1. **Never delete without understanding**, every recommendation explains itself.
2. **Never delete without a safety net**, all future deletions go through quarantine.
3. **Allowlist, not blocklist**, unknown files default to *keep*, never *safe*.
4. **Speed matters**, parallel scanning today, NTFS MFT reading planned.
5. **Community-driven intelligence**, profiles are YAML, peer-reviewed, and testable.

## Project layout

```
crates/disksight-core/   The engine: scanner, profile matcher, classifier. No GUI deps.
crates/disksight-cli/    CLI harness, scan and get recommendations from a terminal.
src-tauri/               Tauri v2 desktop shell (IPC commands, embedded profiles).
src/                     React + TypeScript frontend (treemap, tables, detail panel).
profiles/                The app profile database (YAML, one file per app).
docs/                    Architecture, profile format, safety policy.
```

## Building

Prerequisites: Rust (stable), Node.js 20+, and the
[Tauri v2 Windows prerequisites](https://tauri.app/start/prerequisites/) (WebView2, MSVC).

```powershell
npm install          # frontend dependencies
npm run tauri dev    # run the desktop app (debug)
npm run tauri build  # produce a release build

# Engine only, no GUI needed:
cargo test -p disksight-core
cargo run -p disksight-cli --release -- scan C:\Users\you\AppData\Local
cargo run -p disksight-cli --release -- profiles
```

## The CLI

The engine is fully usable from the terminal, which is also how we test it:

```
disksight scan <path> [--top N] [--json] [--profiles <dir>] [--follow-links]
disksight profiles [--profiles <dir>]
```

`scan` prints a classification summary (safe / review / keep / unknown bytes),
per-app recommendations sorted by recoverable size, and the largest files.
`--json` emits the full structured report. The path argument accepts `%VAR%`
environment references (e.g. `disksight scan %LOCALAPPDATA%`).

## Testing

```powershell
cargo test --workspace     # engine unit tests, end-to-end scan test,
                           # and profile database validation
cargo clippy --workspace -- -D warnings
npm test                   # treemap layout + formatting tests (vitest)
```

The profile validation tests enforce the safety policy mechanically: every
`safe` rule must document consequences and regeneration, and no `safe` rule
may target a forbidden system location.

## Contributing app profiles

The profile database is DiskSight's highest-value asset. See
[docs/PROFILE_FORMAT.md](docs/PROFILE_FORMAT.md) for the schema and
[docs/SAFETY.md](docs/SAFETY.md) for the evidence required (`verified` rules
need an official source or tested confirmation; unknown paths are always kept).

## License

MIT
