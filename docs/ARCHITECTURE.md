# Architecture

## Overview

```
┌────────────────────────────────────────────────────┐
│ React + TypeScript frontend (src/)                 │
│   Treemap (canvas, squarified) · Largest files ·   │
│   Recommendations · Apps · Detail panel            │
└──────────────────────┬─────────────────────────────┘
                       │ Tauri IPC (commands + events)
┌──────────────────────┴─────────────────────────────┐
│ src-tauri/ , desktop shell                        │
│   AppState { ProfileEngine, Option<AnalyzedScan> } │
│   commands.rs: start_scan, get_treemap,            │
│   get_node_details, get_recommendations,           │
│   get_top_files, get_apps, list_drives,            │
│   open_in_explorer                                 │
│   profiles/ embedded at compile time (include_dir) │
└──────────────────────┬─────────────────────────────┘
                       │ plain Rust API
┌──────────────────────┴─────────────────────────────┐
│ crates/mogos-stat-core, the engine (no GUI deps)   │
│   scanner/   jwalk parallel walk → flat DFS arena  │
│   profiles/  YAML parse → env expand → GlobSet     │
│   analyzer/  classifier + summary/recommendations  │
│   cleaner/   quarantine, restore, purge + guard    │
│   db.rs      SQLite history, settings, manifest    │
└────────────────────────────────────────────────────┘
```

`crates/mogos-stat-cli` wraps the same engine for terminal use and testing.

## Key design decisions

### Flat DFS arena instead of a pointer tree

The scanner stores every node in one `Vec<FileNode>` in depth-first order with
a `parent: Option<u32>` index. Consequences:

- **Aggregation is one reverse pass**, children always come after parents, so
  a single `for i in (1..n).rev()` rolls up directory sizes and file counts.
- **Classification is one forward pass**, parents are classified before
  children, so unmatched children can inherit their parent's rule (attribution
  of files deep inside a matched cache dir) without re-matching.
- Cache-friendly, compact (500k files ≈ tens of MB), trivially serializable,
  and node IDs (`u32` indices) are stable handles across the IPC boundary.

### jwalk for scanning

jwalk reads directories on a rayon thread pool but *yields entries in DFS
order*, which is exactly what the arena needs. Long paths get the `\\?\`
prefix; junctions/symlinks are detected but never followed (no double
counting); unreadable directories are recorded as issues, never a crash.
The MFT reader (Phase 4) will slot in behind the same `ScanResult` type.

### One GlobSet for all rules

All profile patterns across all apps compile into a single
`globset::GlobSet` (regex-set based, one pass per path). Patterns ending in
`/**` also register their base directory so the folder node itself is
classified. A per-glob → rule table maps hits back to (profile, rule); ties
are broken by pattern length, then by safest classification.

### Profiles embedded, engine data-driven

`src-tauri` embeds `profiles/*.yaml` via `include_dir!` so the binary is
self-contained. Template inheritance (`chromium-base`, `electron-base`) is
resolved at load time by `${VAR}` substitution. A future auto-updater can
layer newer profiles from the community repo over the embedded set.

### State & IPC

A completed scan is analyzed once (`classify` + child adjacency index +
summary) and stored as `Arc<AnalyzedScan>` in Tauri-managed state. All reads
(`get_treemap`, `get_node_details`, ...) are cheap queries against that
immutable snapshot, so the UI never blocks. Scan progress streams over the
`scan-progress` event channel (throttled to every 4096 entries).

### Quarantine (Phase 2)

"Delete" renames paths into `<drive>:\MogosStat\Quarantine\<batch>\<mirrored
path>` and records them in the manifest tables. Same-volume renames are
instant and never touch file bytes; the rare cross-volume fallback (mount
points) copies with size verification before removing the source. Each
cleanup is a batch (restorable as a unit); grace-period expiry is checked on
launch only. `cleaner/forbidden.rs` unconditionally refuses system
locations, and the command layer refuses keep/unknown nodes, so the only
reachable delete path starts from an explicit user action on a safe or
caution group. Quarantined data still occupies disk until purged; the UI
says so rather than pretending space was freed.

### Duplicates (Phase 3)

`analyzer/duplicates.rs` finds confirmed duplicates in three narrowing
phases (size buckets, head+tail 4 KiB samples, full SHA-256) so almost no
file is fully read; hashing runs on the rayon pool with progress callbacks.
Sets rank by wasted bytes and order copies so the suggested keeper comes
first. The Quick Clean buckets (`src/lib/quickclean.ts`) are a pure
frontend fold over the recommendation groups: same engine, same quarantine
path, no new deletion surface.

### MFT scanning (Phase 4)

`scanner/mft.rs` reads every record straight from the volume's Master File
Table via the `ntfs` crate over a sector-aligned raw-volume reader, then
assembles the same DFS-ordered arena the walker produces (unit-tested with
synthetic records, including orphan handling). `scan_auto` dispatches: MFT
for drive roots when the raw volume opens (elevated + NTFS), the walker for
everything else, with a logged silent fallback. Hardlinked content appears
once, under its first Win32 name.

### Trending and monitoring (Phase 4)

Each scan records the hosting drive's free/total space; the Trending tab
charts the series and predicts days-until-full from a least-squares slope.
A 15-minute free-space check can notify below a configured threshold and,
opt-in, the window closes to the tray to keep monitoring. It only ever
notifies: no background cleanup exists anywhere in the app.
