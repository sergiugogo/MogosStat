//! Quarantine operations: move paths into a quarantine folder (never
//! deleting), restore them to their original locations, and permanently
//! purge them on request or after the grace period.
//!
//! Moves are same-volume renames wherever possible: instant, and the file
//! bytes are never touched. Only the rare cross-volume fallback (mount
//! points) copies data, and that path verifies sizes before deleting the
//! source.

use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::forbidden::forbidden_reason;
use super::secure_dir::ensure_secure_dir;
use crate::db::{Db, DbError, QuarantineBatch, QuarantineItem};

pub const STATE_QUARANTINED: &str = "quarantined";
pub const STATE_RESTORED: &str = "restored";
pub const STATE_PURGED: &str = "purged";
pub const STATE_FAILED: &str = "failed";

/// ERROR_NOT_SAME_DEVICE on Windows, EXDEV on Unix: rename across volumes.
const CROSS_DEVICE: i32 = 17;

pub const DEFAULT_GRACE_DAYS: u32 = 7;

/// One path to clean. `size_hint` avoids re-walking directories whose size
/// the scan arena already knows.
pub struct CleanRequest {
    pub path: PathBuf,
    pub size_hint: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkippedPath {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CleanReport {
    /// None when nothing could be moved (batch not created).
    pub batch_id: Option<i64>,
    pub moved_count: usize,
    pub moved_bytes: u64,
    pub skipped: Vec<SkippedPath>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ItemOutcome {
    pub item_id: i64,
    pub original_path: String,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchView {
    pub batch: QuarantineBatch,
    pub items: Vec<QuarantineItem>,
    pub pending_bytes: u64,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Grace period from settings; falls back to the 7-day default.
/// 0 means manual purge only.
pub fn grace_days(db: &Db) -> u32 {
    db.get_setting("grace_days")
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_GRACE_DAYS)
}

/// Per-volume quarantine root. Keeping the root on the same volume as the
/// cleaned files makes every move a rename.
///
/// On the volume that hosts `%LOCALAPPDATA%` the root lives inside it:
/// still a same-volume rename, and Windows already restricts that tree to
/// the owning user, so no ACL surgery is needed. Everywhere else the root
/// has to sit at `<drive>:\MogosStat\Quarantine`, directly beneath a volume
/// root whose default ACEs grant every authenticated local user read *and*
/// modify on anything created below it. [`ensure_secure_dir`] replaces those
/// before a single byte is moved in.
pub fn quarantine_root_for(path: &Path) -> Result<PathBuf, String> {
    let drive = drive_letter(path).ok_or_else(|| {
        if matches!(path.components().next(), Some(Component::Prefix(_))) {
            "only paths on local drives can be quarantined".to_string()
        } else {
            "only absolute paths can be quarantined".to_string()
        }
    })?;
    if let Some(local) = local_app_data_quarantine() {
        if drive_letter(&local) == Some(drive) {
            return Ok(local);
        }
    }
    Ok(PathBuf::from(format!("{drive}:\\MogosStat\\Quarantine")))
}

/// Uppercase drive letter of an absolute `X:\...` path.
fn drive_letter(path: &Path) -> Option<char> {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            let p = prefix.as_os_str().to_string_lossy().to_string();
            let mut chars = p.chars();
            let letter = chars.next()?;
            if p.len() == 2 && chars.next() == Some(':') && letter.is_ascii_alphabetic() {
                Some(letter.to_ascii_uppercase())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// `%LOCALAPPDATA%\MogosStat\Quarantine`, when the variable is set.
fn local_app_data_quarantine() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|d| PathBuf::from(d).join("MogosStat").join("Quarantine"))
}

/// Mirror an original path under `<root>\<batch>\<DRIVE>\...` so restore is
/// unambiguous and two items can never collide.
fn destination_for(root: &Path, batch_id: i64, original: &Path) -> PathBuf {
    let mut dest = root.join(batch_id.to_string());
    for component in original.components() {
        match component {
            Component::Prefix(p) => {
                let letters: String = p
                    .as_os_str()
                    .to_string_lossy()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect();
                dest.push(if letters.is_empty() {
                    "_".into()
                } else {
                    letters
                });
            }
            Component::RootDir => {}
            other => dest.push(other.as_os_str()),
        }
    }
    dest
}

/// Move a path, preferring an instant rename; falls back to a verified
/// copy + delete only when the destination is on a different volume.
fn move_path(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {parent:?}: {e}"))?;
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(CROSS_DEVICE) => {
            copy_recursively(src, dst)?;
            if src.is_dir() {
                std::fs::remove_dir_all(src)
            } else {
                std::fs::remove_file(src)
            }
            .map_err(|e| format!("copied, but cannot remove source {src:?}: {e}"))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Depth ceiling for the two recursive helpers below. Windows paths cap out
/// far shallower than this even with `\\?\`; the limit exists so a reparse
/// point that survives the guards cannot turn a cycle into a stack overflow.
const MAX_RECURSION_DEPTH: u32 = 128;

/// Copy for the cross-volume fallback; verifies each file's size so the
/// source is never deleted after a short write.
fn copy_recursively(src: &Path, dst: &Path) -> Result<(), String> {
    copy_recursively_at(src, dst, 0)
}

fn copy_recursively_at(src: &Path, dst: &Path, depth: u32) -> Result<(), String> {
    if depth > MAX_RECURSION_DEPTH {
        return Err(format!(
            "{src:?} is nested deeper than {MAX_RECURSION_DEPTH} levels"
        ));
    }
    // symlink_metadata, so a link is never followed into its target: the
    // file-size check below then fails closed for one, because a link's own
    // length never matches the bytes `fs::copy` would read through it.
    let meta = std::fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "{src:?} is a symlink or junction; refusing to copy"
        ));
    }
    if meta.is_dir() {
        std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_recursively_at(&entry.path(), &dst.join(entry.file_name()), depth + 1)?;
        }
        Ok(())
    } else {
        let written = std::fs::copy(src, dst).map_err(|e| e.to_string())?;
        if written != meta.len() {
            return Err(format!(
                "size mismatch copying {src:?}: wrote {written} of {} bytes",
                meta.len()
            ));
        }
        Ok(())
    }
}

/// Recursive byte total. Skips reparse points rather than descending
/// through them, so a junction pointing at an ancestor cannot recurse
/// forever, and linked content is not counted against the directory that
/// merely links to it.
fn dir_size(path: &Path) -> u64 {
    dir_size_at(path, 0)
}

fn dir_size_at(path: &Path, depth: u32) -> u64 {
    if depth > MAX_RECURSION_DEPTH {
        return 0;
    }
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            // symlink_metadata: `entry.metadata()` follows reparse points.
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                total += dir_size_at(&entry.path(), depth + 1);
            } else {
                total += meta.len();
            }
        }
    }
    total
}

/// After restoring or purging, remove now-empty mirror directories, walking
/// up until the quarantine root (never removing the root itself).
fn prune_empty_parents(start: Option<&Path>) {
    let mut current = start;
    while let Some(dir) = current {
        let is_root = dir
            .file_name()
            .map(|n| n.to_string_lossy().eq_ignore_ascii_case("quarantine"))
            .unwrap_or(true);
        if is_root || std::fs::remove_dir(dir).is_err() {
            break;
        }
        current = dir.parent();
    }
}

/// Move the requested paths into quarantine as one batch. Forbidden paths
/// are refused per item (recorded in `skipped`), never moved. Nothing is
/// deleted here under any circumstance.
pub fn quarantine_paths(
    db: &Db,
    label: &str,
    scan_root: Option<&str>,
    requests: &[CleanRequest],
    grace_days: u32,
    root_override: Option<&Path>,
) -> Result<CleanReport, DbError> {
    let mut skipped = Vec::new();
    let mut valid: Vec<(&CleanRequest, PathBuf)> = Vec::new();

    // Resolve roots first so they can also serve as protected locations.
    let mut protected: Vec<PathBuf> = Vec::new();
    for request in requests {
        let root = match root_override {
            Some(r) => Ok(r.to_path_buf()),
            None => quarantine_root_for(&request.path),
        };
        match root {
            Ok(root) => {
                if !protected.contains(&root) {
                    protected.push(root.clone());
                }
                valid.push((request, root));
            }
            Err(reason) => skipped.push(SkippedPath {
                path: request.path.display().to_string(),
                reason,
            }),
        }
    }

    // Establish every root with a restrictive DACL *before* anything moves
    // into it. A root that cannot be secured (or that another local user
    // created first, which they can do at a volume root) takes every request
    // bound for it out of the batch rather than quarantining into a location
    // other users can read or tamper with.
    let mut root_errors: Vec<(PathBuf, String)> = Vec::new();
    for root in &protected {
        if let Err(e) = ensure_secure_dir(root) {
            root_errors.push((root.clone(), e.reason));
        }
    }

    let mut moveable: Vec<(&CleanRequest, PathBuf)> = Vec::new();
    for (request, root) in valid {
        if let Some((_, reason)) = root_errors.iter().find(|(r, _)| *r == root) {
            skipped.push(SkippedPath {
                path: request.path.display().to_string(),
                reason: reason.clone(),
            });
        } else if let Some(reason) = forbidden_reason(&request.path, &protected) {
            skipped.push(SkippedPath {
                path: request.path.display().to_string(),
                reason,
            });
        } else if !request.path.exists() {
            skipped.push(SkippedPath {
                path: request.path.display().to_string(),
                reason: "path no longer exists".into(),
            });
        } else {
            moveable.push((request, root));
        }
    }

    if moveable.is_empty() {
        return Ok(CleanReport {
            batch_id: None,
            moved_count: 0,
            moved_bytes: 0,
            skipped,
        });
    }

    let created_at = now_unix();
    let expires_at = (grace_days > 0).then(|| created_at + i64::from(grace_days) * 86_400);
    let batch_id = db.create_quarantine_batch(label, created_at, expires_at, scan_root)?;

    let mut moved_count = 0;
    let mut moved_bytes = 0u64;
    for (request, root) in moveable {
        let original = &request.path;
        let dest = destination_for(&root, batch_id, original);
        let meta = std::fs::symlink_metadata(original).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = request.size_hint.unwrap_or_else(|| {
            meta.as_ref()
                .map(|m| {
                    if m.is_dir() {
                        dir_size(original)
                    } else {
                        m.len()
                    }
                })
                .unwrap_or(0)
        });
        let mtime = meta
            .as_ref()
            .filter(|m| !m.is_dir())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);

        match move_path(original, &dest) {
            Ok(()) => {
                db.insert_quarantine_item(
                    batch_id,
                    &original.display().to_string(),
                    &dest.display().to_string(),
                    size as i64,
                    is_dir,
                    mtime,
                    STATE_QUARANTINED,
                    None,
                )?;
                moved_count += 1;
                moved_bytes += size;
            }
            Err(error) => {
                db.insert_quarantine_item(
                    batch_id,
                    &original.display().to_string(),
                    &dest.display().to_string(),
                    size as i64,
                    is_dir,
                    mtime,
                    STATE_FAILED,
                    Some(&error),
                )?;
                skipped.push(SkippedPath {
                    path: original.display().to_string(),
                    reason: error,
                });
            }
        }
    }

    Ok(CleanReport {
        batch_id: Some(batch_id),
        moved_count,
        moved_bytes,
        skipped,
    })
}

/// Move items back to their original locations. Never overwrites: if
/// something new exists at the original path the item stays quarantined
/// and the outcome reports the conflict.
pub fn restore_items(db: &Db, item_ids: &[i64]) -> Result<Vec<ItemOutcome>, DbError> {
    let mut outcomes = Vec::new();
    for item in db.quarantine_items_by_ids(item_ids)? {
        if item.state != STATE_QUARANTINED {
            outcomes.push(ItemOutcome {
                item_id: item.id,
                original_path: item.original_path,
                ok: false,
                error: Some(format!("item is already {}", item.state)),
            });
            continue;
        }
        let original = PathBuf::from(&item.original_path);
        let quarantined = PathBuf::from(&item.quarantine_path);
        if original.exists() {
            outcomes.push(ItemOutcome {
                item_id: item.id,
                original_path: item.original_path,
                ok: false,
                error: Some(
                    "a new file exists at the original location; restore skipped to avoid \
                     overwriting it"
                        .into(),
                ),
            });
            continue;
        }
        match move_path(&quarantined, &original) {
            Ok(()) => {
                db.set_quarantine_item_state(item.id, STATE_RESTORED, None)?;
                prune_empty_parents(quarantined.parent());
                outcomes.push(ItemOutcome {
                    item_id: item.id,
                    original_path: item.original_path,
                    ok: true,
                    error: None,
                });
            }
            Err(error) => {
                outcomes.push(ItemOutcome {
                    item_id: item.id,
                    original_path: item.original_path,
                    ok: false,
                    error: Some(error),
                });
            }
        }
    }
    Ok(outcomes)
}

/// Permanently delete quarantined items from disk. The only place in
/// Mogo's Stat where data is actually removed.
pub fn purge_items(db: &Db, item_ids: &[i64]) -> Result<Vec<ItemOutcome>, DbError> {
    let mut outcomes = Vec::new();
    for item in db.quarantine_items_by_ids(item_ids)? {
        if item.state != STATE_QUARANTINED {
            outcomes.push(ItemOutcome {
                item_id: item.id,
                original_path: item.original_path,
                ok: false,
                error: Some(format!("item is already {}", item.state)),
            });
            continue;
        }
        let quarantined = PathBuf::from(&item.quarantine_path);
        let result = if !quarantined.exists() {
            Ok(()) // already gone; record it as purged
        } else if item.is_dir {
            std::fs::remove_dir_all(&quarantined).map_err(|e| e.to_string())
        } else {
            std::fs::remove_file(&quarantined).map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => {
                db.set_quarantine_item_state(item.id, STATE_PURGED, None)?;
                prune_empty_parents(quarantined.parent());
                outcomes.push(ItemOutcome {
                    item_id: item.id,
                    original_path: item.original_path,
                    ok: true,
                    error: None,
                });
            }
            Err(error) => outcomes.push(ItemOutcome {
                item_id: item.id,
                original_path: item.original_path,
                ok: false,
                error: Some(error),
            }),
        }
    }
    Ok(outcomes)
}

#[derive(Debug, Clone, Serialize)]
pub struct PurgeSummary {
    pub purged_count: usize,
    pub purged_bytes: u64,
}

/// Purge every item whose batch grace period has passed. Called on app
/// launch (the one sanctioned automatic deletion: it only removes data the
/// user already staged for deletion).
pub fn purge_expired(db: &Db) -> Result<PurgeSummary, DbError> {
    let expired = db.expired_quarantine_items(now_unix())?;
    let ids: Vec<i64> = expired.iter().map(|i| i.id).collect();
    let bytes: u64 = expired.iter().map(|i| i.size.max(0) as u64).sum();
    let outcomes = purge_items(db, &ids)?;
    let purged_count = outcomes.iter().filter(|o| o.ok).count();
    Ok(PurgeSummary {
        purged_count,
        purged_bytes: if purged_count == ids.len() { bytes } else { 0 },
    })
}

/// Everything in quarantine, newest batch first, with per-batch pending
/// byte totals.
pub fn list_quarantine(db: &Db) -> Result<Vec<BatchView>, DbError> {
    let mut views = Vec::new();
    for batch in db.quarantine_batches()? {
        let items = db.quarantine_items_of_batch(batch.id)?;
        let pending_bytes = items
            .iter()
            .filter(|i| i.state == STATE_QUARANTINED)
            .map(|i| i.size.max(0) as u64)
            .sum();
        views.push(BatchView {
            batch,
            items,
            pending_bytes,
        });
    }
    Ok(views)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf, // quarantine root override
        data: PathBuf, // where test files live
        db: Db,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Quarantine");
        let data = dir.path().join("data");
        fs::create_dir_all(&data).unwrap();
        Fixture {
            root,
            data,
            db: Db::open_in_memory().unwrap(),
            _dir: dir,
        }
    }

    fn clean(f: &Fixture, paths: &[&Path], grace: u32) -> CleanReport {
        let requests: Vec<CleanRequest> = paths
            .iter()
            .map(|p| CleanRequest {
                path: p.to_path_buf(),
                size_hint: None,
            })
            .collect();
        quarantine_paths(&f.db, "test batch", None, &requests, grace, Some(&f.root)).unwrap()
    }

    #[test]
    fn quarantine_and_restore_round_trip() {
        let f = fixture();
        let file = f.data.join("cache.bin");
        fs::write(&file, b"cached-data").unwrap();
        let dir = f.data.join("cache-dir");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/inner.txt"), b"inner").unwrap();

        let report = clean(&f, &[&file, &dir], 7);
        assert_eq!(report.moved_count, 2);
        assert!(report.skipped.is_empty());
        assert!(!file.exists() && !dir.exists(), "originals moved away");
        assert_eq!(report.moved_bytes, 11 + 5);

        let views = list_quarantine(&f.db).unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].items.len(), 2);
        assert_eq!(views[0].pending_bytes, 16);
        assert!(views[0].batch.expires_at.is_some());

        // Restore everything; contents must be byte-identical.
        let ids: Vec<i64> = views[0].items.iter().map(|i| i.id).collect();
        let outcomes = restore_items(&f.db, &ids).unwrap();
        assert!(outcomes.iter().all(|o| o.ok));
        assert_eq!(fs::read(&file).unwrap(), b"cached-data");
        assert_eq!(fs::read(dir.join("sub/inner.txt")).unwrap(), b"inner");
        assert_eq!(f.db.quarantine_pending_total().unwrap(), 0);
    }

    #[test]
    fn restore_never_overwrites_a_new_file() {
        let f = fixture();
        let file = f.data.join("settings.json");
        fs::write(&file, b"old").unwrap();
        clean(&f, &[&file], 7);

        // Something recreated the file after cleanup.
        fs::write(&file, b"new").unwrap();

        let views = list_quarantine(&f.db).unwrap();
        let ids: Vec<i64> = views[0].items.iter().map(|i| i.id).collect();
        let outcomes = restore_items(&f.db, &ids).unwrap();
        assert!(!outcomes[0].ok);
        assert!(outcomes[0].error.as_deref().unwrap().contains("new file"));
        assert_eq!(fs::read(&file).unwrap(), b"new", "existing file untouched");
        // Item stays in quarantine, still restorable/purgeable later.
        assert_eq!(f.db.quarantine_pending_total().unwrap(), 3);
    }

    #[test]
    fn purge_deletes_permanently_and_only_once() {
        let f = fixture();
        let file = f.data.join("junk.tmp");
        fs::write(&file, b"junk!").unwrap();
        clean(&f, &[&file], 7);

        let views = list_quarantine(&f.db).unwrap();
        let ids: Vec<i64> = views[0].items.iter().map(|i| i.id).collect();
        let outcomes = purge_items(&f.db, &ids).unwrap();
        assert!(outcomes[0].ok);
        assert_eq!(f.db.quarantine_pending_total().unwrap(), 0);

        // Second purge of the same item is refused, not repeated.
        let again = purge_items(&f.db, &ids).unwrap();
        assert!(!again[0].ok);
    }

    #[test]
    fn expired_batches_are_purged_and_manual_ones_kept() {
        let f = fixture();
        let old = f.data.join("old.bin");
        let manual = f.data.join("manual.bin");
        fs::write(&old, b"old").unwrap();
        fs::write(&manual, b"manual").unwrap();

        // Backdate an expiring batch by writing it directly.
        let batch =
            f.db.create_quarantine_batch("expired", 1_000, Some(2_000), None)
                .unwrap();
        let dest = destination_for(&f.root, batch, &old);
        move_path(&old, &dest).unwrap();
        f.db.insert_quarantine_item(
            batch,
            &old.display().to_string(),
            &dest.display().to_string(),
            3,
            false,
            None,
            STATE_QUARANTINED,
            None,
        )
        .unwrap();

        // Manual-only batch (grace 0 => no expiry).
        clean(&f, &[&manual], 0);

        let summary = purge_expired(&f.db).unwrap();
        assert_eq!(summary.purged_count, 1);
        assert_eq!(summary.purged_bytes, 3);
        assert!(!dest.exists());
        assert_eq!(
            f.db.quarantine_pending_total().unwrap(),
            6,
            "manual batch untouched"
        );
    }

    #[test]
    fn forbidden_paths_are_refused_without_a_batch() {
        let f = fixture();
        let report = clean(&f, &[Path::new(r"C:\Windows\System32\kernel32.dll")], 7);
        assert_eq!(report.moved_count, 0);
        assert!(report.batch_id.is_none(), "no batch for nothing moved");
        assert_eq!(report.skipped.len(), 1);
        assert!(list_quarantine(&f.db).unwrap().is_empty());
    }

    /// The root is chosen so the move stays a same-volume rename, and the
    /// volume hosting %LOCALAPPDATA% uses that already-restricted tree
    /// instead of a fresh folder at the volume root.
    #[test]
    fn root_selection_prefers_local_app_data_on_its_own_volume() {
        std::env::set_var("LOCALAPPDATA", r"C:\Users\test\AppData\Local");

        let same_volume = quarantine_root_for(Path::new(r"C:\Users\test\thing\x")).unwrap();
        assert_eq!(
            same_volume,
            PathBuf::from(r"C:\Users\test\AppData\Local\MogosStat\Quarantine")
        );

        // A different volume cannot use it and must stay same-volume.
        let other = quarantine_root_for(Path::new(r"D:\games\cache\x")).unwrap();
        assert_eq!(other, PathBuf::from(r"D:\MogosStat\Quarantine"));

        assert!(quarantine_root_for(Path::new(r"\\server\share\x")).is_err());
        assert!(quarantine_root_for(Path::new("relative/path")).is_err());
    }

    /// A junction inside an otherwise cleanable directory must be refused,
    /// not renamed: moving the link would carry it away, and its target must
    /// stay untouched either way.
    #[cfg(windows)]
    #[test]
    fn junctions_are_refused_and_their_target_survives() {
        let f = fixture();
        let outside = f.data.join("precious");
        std::fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep.txt"), b"precious-data").unwrap();

        let link = f.data.join("cache-link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !made {
            return; // junction creation unavailable in this environment
        }

        let report = clean(&f, &[&link], 7);
        assert_eq!(report.moved_count, 0, "a junction must never be moved");
        assert_eq!(report.skipped.len(), 1);
        assert!(link.exists(), "the junction itself is left in place");
        assert_eq!(
            fs::read(outside.join("keep.txt")).unwrap(),
            b"precious-data",
            "the junction target must be untouched"
        );
    }

    /// Directory sizing must not descend through a junction, or a link back
    /// to an ancestor would recurse until the stack gives out.
    #[cfg(windows)]
    #[test]
    fn dir_size_does_not_follow_junctions() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join("a.bin"), vec![0u8; 64]).unwrap();

        let loop_link = tree.join("loop");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&loop_link)
            .arg(&tree) // points at its own parent
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !made {
            return;
        }
        assert_eq!(dir_size(&tree), 64, "linked content must not be counted");
    }

    #[cfg(windows)]
    #[test]
    fn locked_files_are_skipped_not_crashed() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = fixture();
        let file = f.data.join("locked.db");
        fs::write(&file, b"locked-content").unwrap();

        // Hold the file open with no sharing at all.
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();

        let report = clean(&f, &[&file], 7);
        assert_eq!(report.moved_count, 0);
        assert_eq!(report.skipped.len(), 1);
        assert!(file.exists(), "locked file untouched");

        // Release the lock before verifying content (our own read would
        // otherwise hit the same sharing violation the cleaner did).
        drop(handle);
        assert_eq!(fs::read(&file).unwrap(), b"locked-content");
    }
}
