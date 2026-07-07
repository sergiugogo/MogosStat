# Changelog

## 0.1.0 (unreleased) - Phase 1: read-only analyzer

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
