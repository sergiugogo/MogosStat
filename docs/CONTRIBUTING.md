# Contributing to DiskSight

## Ways to contribute

1. **App profiles**, the highest-value contribution. See
   [PROFILE_FORMAT.md](PROFILE_FORMAT.md) for the schema and
   [SAFETY.md](SAFETY.md) for the testing evidence required.
2. **Engine / UI code**, Rust core, Tauri shell, React frontend.
3. **Testing**, run DiskSight on your machine and report misclassifications
   (a path marked `safe` that shouldn't be is a **critical** bug).

## Development setup

```powershell
npm install
npm run tauri dev        # desktop app with hot reload
cargo test -p disksight-core
cargo run -p disksight-cli -- scan <path>   # engine without GUI
```

## Before you open a PR

- `cargo test` and `cargo clippy --workspace -- -D warnings` pass
- `cargo fmt --all` applied
- `npm run build` passes (tsc strict + vite)
- New engine behavior has unit tests in `disksight-core`
- New/changed profiles: include the testing evidence from SAFETY.md in the PR
  description

## Misclassification reports

Open an issue with: the path, the app that owns it, what DiskSight said, what
it should say, and (ideally) a link to documentation about that path. Reports
that a `safe` rule endangered real data are treated as release blockers.
