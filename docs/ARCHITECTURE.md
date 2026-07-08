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
│ crates/disksight-core, the engine (no GUI deps)   │
│   scanner/   jwalk parallel walk → flat DFS arena  │
│   profiles/  YAML parse → env expand → GlobSet     │
│   analyzer/  classifier + summary/recommendations  │
│   db.rs      SQLite scan history + settings        │
└────────────────────────────────────────────────────┘
```

`crates/disksight-cli` wraps the same engine for terminal use and testing.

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

## Phase roadmap hooks

- **Phase 2 (quarantine + cleanup):** new `cleaner/` module in core; the
  recommendation groups already carry `top_nodes` (the roots of matched
  subtrees), which are exactly the move targets.
- **Phase 3 (duplicates, age):** operate on the same arena; timestamps are
  already collected.
- **Phase 4 (MFT):** implement `scanner/mft.rs` returning the same
  `ScanResult`; fall back to the walker when not elevated or non-NTFS.
