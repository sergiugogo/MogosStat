# Changelog

## 0.5.0 (unreleased) - Phase 4: monitoring, performance and packaging

- MFT scanner (spec F1): drive-root scans read the NTFS Master File Table
  directly (elevated processes only) for near-instant full-drive scans;
  everything else, and any failure to open the raw volume, silently uses
  the parallel walker. Both paths produce identical result shapes;
  hardlinked content is counted once.
- Disk space trending (spec F12): every scan records the hosting drive's
  free/total space; the Trending tab charts scanned size and free space
  over time and predicts days-until-full from the free-space slope.
- Low disk space alerts: configurable GB threshold checked every 15
  minutes; optional close-to-tray keeps monitoring after the window
  closes (opt-in; closing quits by default). Alerts only notify; per the
  safety rules nothing is ever cleaned in the background.
- Exports (spec F13): JSON (full structured report) and a self-contained
  HTML report join the CSV export.
- Profile database updates: profiles can be refreshed from a configured
  URL into %LOCALAPPDATA%\DiskSight\profiles, layered over the embedded
  set by app id; the whole set is validated before anything is written,
  and a broken override can never brick the app (embedded fallback).
- Release packaging: tag-triggered GitHub workflow builds and attaches
  the MSI; see docs/RELEASING.md.

## 0.4.0 (unreleased) - Phase 2 completion + Phase 3: advanced analysis

- Quick Clean panel (spec F6): safe recommendation groups folded into
  one-click categories (Browser Caches, Temp Files, IDE & Tool Caches,
  Package Manager Caches, Build Artifacts, Logs, ...) with per-category
  cleaning and a confirmed "Clean All Safe" button; everything still goes
  through quarantine.
- Per-app cache wipe from the Apps tab.
- Duplicate file finder (spec F9): size grouping, head+tail sampling, then
  parallel SHA-256 confirmation; results ranked by wasted bytes with a
  suggested keeper per set (copies in Downloads/Temp sort last); system
  and Program Files locations excluded; live hashing progress.
- Age analysis (spec F11): treemap gains an age color mode (cool = recent,
  warm = untouched for years) with a legend, honoring the machine's
  last-access reliability.
- Largest-files view gains a minimum-size quick filter (spec F10).
- Orphaned app data: recommendation groups from apps that are no longer
  installed are badged (spec F7).
- "I use these apps" (spec F5, minimal): per-app usage selector persisted
  in settings; data from apps you marked unused is badged in
  recommendations.

## 0.3.0 (unreleased) - Phase 2: safe cleanup

- Quarantine engine: "Clean" moves files into a per-volume quarantine
  folder (instant same-volume renames; verified copy fallback across
  volumes) and records every item in the manifest database. Nothing is
  permanently deleted until the grace period (default 7 days, configurable
  to 14/30/manual) expires or the user purges explicitly.
- Restore puts batches or items back exactly where they were and never
  overwrites a file that reappeared at the original location.
- Hard-rule guard: system locations (System32, WinSxS, Boot, System Volume
  Information), quarantine folders, and DiskSight's own directory are
  structurally refused; locked files are skipped and reported.
- Clean buttons on safe recommendation cards (caution requires an inline
  confirmation); the command layer refuses keep and unknown nodes.
- Quarantine tab: pending-space banner, per-batch restore and permanent
  delete, grace-period setting, manual purge of expired batches; expired
  batches auto-purge on launch with a visible notice.

## 0.2.0 (unreleased)

Hardening pass (no known open findings):

- Scanner: file metadata is now read on the worker pool instead of one
  serialized syscall per entry on the consumer thread (major scan speedup).
- query_files no longer allocates per node during text search (incremental
  dir paths + reused buffer + allocation-free case-insensitive matching).
- Treemap child lists are pre-sorted once at scan time; navigation no longer
  clones and re-sorts per click.
- App detection now checks running processes (Tauri and CLI), so apps
  installed to custom locations are still detected; `detection.processes`
  in profiles is no longer dead config.
- A strict Content-Security-Policy replaces `csp: null`.
- `full_path` no longer depends on the root node's name label; dead code
  removed (`children_of`, unused root re-exports, `get_top_files` command).
- NodeDetails and the CSV export serialize enums through serde, so all
  surfaces agree on category/confidence strings; CSV exports in the same
  second no longer overwrite each other.
- Files tab: query failures are shown instead of a silent empty table; the
  truncation notice only appears on real truncation; risk/age dropdowns
  apply instantly (only the text filter is debounced); the age column
  shows and sorts by the same timestamp the filter uses.
- Navigation fetches node details once per drill (previously twice) and
  loads the treemap in parallel; Open in Explorer failures are surfaced.
- The profile validation suite now enforces context conditions on all
  location-independent (`**/`) glob rules.

- Conditional profile rules: `requires_sibling` / `requires_child` anchor
  broad globs to real context, so `**/node_modules` only fires next to a
  `package.json`, `**/target` next to a `Cargo.toml`, `**/bin` and `**/obj`
  next to a .NET project file, and `**/.venv` only when it contains
  `pyvenv.cfg`. Look-alike folders inside installed apps stay unknown/kept.
- SQLite persistence (`%LOCALAPPDATA%\DiskSight\disksight.db`): every scan
  is recorded; the summary strip shows the size delta vs the previous scan
  of the same root; `get_scan_history` IPC command and a settings store lay
  the groundwork for trending (F12).
- Fixed: scanning a drive root (`C:\`) classified nothing due to a
  double-slash in path construction; scanning a junction/symlink root
  panicked; forward-slash or `..` paths silently returned an empty scan;
  env values containing glob metacharacters aborted profile compilation;
  env values with trailing separators silently disabled rules.
- Fixed: unknown files displayed a red "Keep" badge in the Files tab; stale
  file rows could reference the wrong scan after a rescan; failed scans
  wiped the previous results from the UI; Open in Explorer broke on paths
  ending in a backslash; heavy IPC commands ran on the main thread and
  could freeze the window; pre-1970 timestamps were invisible to age
  queries.
- Profile database safety: Outlook's Secure Temp folder (inside INetCache)
  is now protected as keep; Spotify's Data folder is caution with an honest
  offline-downloads warning; Firefox `places.sqlite` upgraded to keep to
  match Chromium bookmark protection; the %TEMP% rule no longer claims
  unimplemented in-use skipping.

## 0.1.0 - Phase 1: read-only analyzer

- Parallel filesystem scanner (jwalk): flat DFS arena, long-path support,
  symlink/junction detection without double counting, graceful handling of
  unreadable paths, progress reporting.
- App profile engine: YAML profiles, `%ENV%` expansion (fail-closed),
  case-insensitive glob matching via a single GlobSet, template inheritance
  with `${VAR}` substitution (chromium-base, electron-base), specificity +
  safest-tier match resolution, registry/path app detection.
- Classifier: every file mapped to a rule or kept-by-default (unknown ⇒ keep,
  structurally enforced); children inherit attribution from matched folders.
- Reports: classification summary, per-rule recommendation groups with
  consequences/regeneration/confidence, largest-files listing.
- 16 bundled profiles: Windows, Chrome, Edge, Brave, Firefox, VS Code,
  JetBrains, Node/npm/yarn/pnpm, Python/pip, Rust/Cargo, .NET/NuGet, Git,
  Steam, Discord, Spotify, Slack (+2 templates).
- Tauri v2 desktop app: scan with live progress, squarified canvas treemap
  with drill-down and risk coloring, largest-files table with filters,
  recommendations view with "you could free X" banner, apps view with
  detection status, detail panel with full explanations, open-in-Explorer.
- `disksight` CLI (clap): `scan` (text or `--json`, `--follow-links`,
  `%VAR%` expansion in the path argument) and `profiles` commands.
- CSV export of the full classified file list to the Downloads folder.
- Age filter in the largest-files view (not accessed in 30/90/180/365 days).
- 20 bundled profiles (added Docker Desktop, WSL, Epic Games, Microsoft
  Office).
- Test suite: engine unit tests, an end-to-end scan/classify/report test on
  a real directory tree, profile database validation (schema quality and
  forbidden-location checks), and vitest coverage of the treemap layout.
