# Safety Policy

The single most important success metric for Mogo's Stat is **zero incidents of data
loss** from following its recommendations. These rules are non-negotiable.

## Hard rules

1. Mogo's Stat must NEVER recommend deleting, nor delete:
   - `C:\Windows\System32\`, `C:\Windows\SysWOW64\`, `C:\Windows\System\`
   - `C:\Windows\WinSxS\` (component store, only DISM may clean it)
   - `C:\Windows\Boot\`, `C:\Windows\Servicing\`, `C:\Windows\Fonts\`,
     `C:\Windows\INF\`, `C:\Windows\assembly\`, `C:\Windows\Microsoft.NET\`
   - `C:\Program Files\`, `C:\Program Files (x86)\`,
     `C:\ProgramData\Microsoft\`
   - registry hives (`NTUSER.DAT`, `UsrClass.dat`),
     `\System Volume Information\`, `\$Recycle.Bin\`
   - `<drive>:\Boot\`, `<drive>:\EFI\`, `<drive>:\Recovery\`
   - `pagefile.sys`, `swapfile.sys`, `hiberfil.sys`, `bootmgr`, `BCD`
   - **any reparse point** (symlink, junction, OneDrive placeholder):
     renaming one carries the link away, and a check run against its target
     would not describe what the rename actually does
   - files currently open/locked by the OS
   - the Mogo's Stat installation directory

   Enforced structurally in `cleaner/forbidden.rs`: every cleanup operation
   calls the guard unconditionally, there is no bypass parameter, and the
   checks deliberately over-block (a backup copy of a system path is also
   refused). Locked files fail their rename and are skipped, never forced.

   The guard **canonicalizes before comparing**, so `..` traversal, 8.3 short
   names (`C:\PROGRA~1`) and junction indirection cannot walk around it, and
   comparison is whole-segment so `\windows\system\` never matches
   `\windows\system32\`. A path that exists but cannot be resolved is
   refused rather than allowed: the guard fails closed.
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
6. **Quarantined data is never left readable or writable by other local
   users.** On the volume hosting `%LOCALAPPDATA%` the quarantine lives
   inside it. Elsewhere it must sit at `<drive>:\MogosStat\Quarantine`,
   directly under a volume root whose default ACEs grant every authenticated
   user read *and* modify on anything created below. `cleaner/secure_dir.rs`
   replaces those with an explicit, non-inheriting DACL (SYSTEM,
   Administrators, the current user) before anything moves in, and refuses a
   pre-existing root owned by anyone else. This matters because restore
   moves an item back to its original path with the privileges of Mogo's Stat: a
   tamperable quarantine is a way to write attacker content into the
   original location.
7. **Downloaded profiles are only as trustworthy as their signature.** A
   profile decides what is classified `safe`, and everything `safe` is
   offered for one-click cleaning, so an attacker who picks the profile set
   picks what gets deleted. Updates require https, a valid Ed25519 signature
   over the index from the key compiled into the build, and a matching
   SHA-256 per file. Builds with no key configured refuse to update rather
   than falling back to unverified downloads. See
   `crates/mogos-stat-core/src/profiles/update.rs`.

## How the code enforces rules 6 and 7

Parsing and compiling a downloaded profile set proves it is well formed, not
that it came from anyone in particular; signature verification is what
establishes provenance, and it happens *before* serde ever sees the bytes.
Profile file names are resolved through `Path::components()` and must be a
single `Normal` component, which rejects drive-relative names like
`C:evil.yaml` that contain no separator and no `..` but still escape the
override directory when joined.

## How the code enforces rule 4

`ClassifiedScan::classification()` in
`crates/mogos-stat-core/src/analyzer/classifier.rs` returns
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
