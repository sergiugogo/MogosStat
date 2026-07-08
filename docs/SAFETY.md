# Safety Policy

DiskSight's single most important success metric is **zero incidents of data
loss** from following its recommendations. These rules are non-negotiable.

## Hard rules

1. DiskSight must NEVER recommend deleting, nor delete:
   - `C:\Windows\System32\`
   - `C:\Windows\WinSxS\` (component store, only DISM may clean it)
   - `C:\Windows\Boot\`
   - registry hives, `\System Volume Information\`
   - files currently open/locked by the OS
   - DiskSight's own installation directory
   Enforced structurally in `cleaner/forbidden.rs`: every cleanup operation
   calls the guard unconditionally, there is no bypass parameter, and the
   checks deliberately over-block (a backup copy of a system path is also
   refused). Locked files fail their rename and are skipped, never forced.
2. No deletion without explicit user action. No background cleanup ever.
   The only automatic removal is the on-launch purge of quarantine batches
   whose grace period expired, which touches only data the user already
   staged for deletion, and reports what it did.
3. Every deletion goes through quarantine first (`cleaner/quarantine.rs`):
   "Clean" renames paths into a per-volume quarantine folder and records
   them in the manifest database. `purge_items` is the only code in the
   project that permanently deletes, and it only accepts items already in
   quarantine. Restore never overwrites a file that reappeared at the
   original location. The UI offers cleaning only on safe and caution
   groups; the command layer refuses keep and unknown nodes outright.
4. **Unknown files default to `keep`.** If a file matches no profile rule it is
   never classified `safe`, the classifier enforces this structurally: there
   is no code path that returns `safe` without a matched rule.
5. Every profile rule carries a `confidence` level; `verified` requires a
   source. `inferred` rules display a warning in the UI.

## How the code enforces rule 4

`ClassifiedScan::classification()` in
`crates/disksight-core/src/analyzer/classifier.rs` returns
`Classification::Keep` for any node with no `MatchInfo`. Tests cover this
(`classifies_and_inherits` asserts unknown files are kept). Any PR that
changes this default must be rejected.

## Testing requirements for new profiles

Every profile PR must include, in the PR description:

- **Test environment:** Windows version and app version tested.
- **Pre-cleanup state:** listing (or screenshot) of the files present.
- **Post-cleanup test:** the app still functions after deleting everything the
  profile marks `safe`.
- **Reboot test:** Windows boots normally afterwards.
- **Regeneration test:** the deleted caches regenerate as the rule describes.

Rules that can't meet this bar must be `community` or `inferred`, or
classified `caution` instead of `safe`.
