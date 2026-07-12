//! Parallel directory walker built on jwalk.
//!
//! This is the fallback (non-MFT) scan path from the spec. jwalk reads
//! directories on a rayon thread pool but yields entries to the consumer in
//! depth-first order, which lets us assign parent indices with a simple
//! per-depth table and aggregate directory sizes in one reverse pass.

use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use jwalk::WalkDirGeneric;

use super::types::{FileNode, ScanError, ScanIssue, ScanProgress, ScanResult};

/// Walker carrying per-entry metadata captured on the worker pool.
/// jwalk's plain `DirEntry::metadata()` performs a fresh stat syscall, so
/// calling it on the single consumer thread would serialize ~one syscall per
/// file and dominate scan time; `process_read_dir` runs on rayon workers.
type MetaWalk = WalkDirGeneric<((), Option<std::fs::Metadata>)>;

const MAX_ISSUES: usize = 10_000;
const PROGRESS_EVERY: u64 = 4_096;

#[derive(Default)]
pub struct ScanOptions {
    /// Follow symlinks/junctions into their targets. Default false so that
    /// linked content is never double-counted.
    pub follow_links: bool,
    /// Worker threads for directory reading; 0 uses jwalk's default.
    pub threads: usize,
    /// Skip the MFT fast path in `scan_auto` even for drive roots.
    pub disable_mft: bool,
}

/// Scan a directory tree and return a flat DFS-ordered arena of nodes with
/// recursive directory sizes already aggregated.
pub fn scan<P: AsRef<Path>>(
    root: P,
    opts: &ScanOptions,
    mut on_progress: impl FnMut(&ScanProgress),
) -> Result<ScanResult, ScanError> {
    let root = root.as_ref();
    if !root.exists() {
        return Err(ScanError::NotFound(root.display().to_string()));
    }
    let started = Instant::now();
    // Canonicalize before walking: it converts forward slashes and resolves
    // '..' (both invalid inside a \\?\ verbatim path) and follows a junction
    // or symlink root to its target so the walk starts on a real directory.
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let display_root = strip_verbatim(&root.display().to_string());
    let walk_root = to_long_path(&root);
    let root_is_dir = std::fs::metadata(&walk_root)
        .map(|m| m.is_dir())
        .unwrap_or(false);

    let mut walk = MetaWalk::new(&walk_root)
        .skip_hidden(false)
        .follow_links(opts.follow_links)
        .sort(false)
        .process_read_dir(|_depth, _path, _state, children| {
            for entry in children.iter_mut().flatten() {
                entry.client_state = entry.metadata().ok();
            }
        });
    if opts.threads > 0 {
        walk = walk.parallelism(jwalk::Parallelism::RayonNewPool(opts.threads));
    }

    let mut nodes: Vec<FileNode> = Vec::with_capacity(64 * 1024);
    let mut issues: Vec<ScanIssue> = Vec::new();
    // parent_at_depth[d] = arena index of the most recent directory seen at
    // depth d. Valid because jwalk yields entries depth-first.
    let mut parent_at_depth: Vec<u32> = Vec::with_capacity(64);
    let mut entries_scanned: u64 = 0;
    let mut last_dir = display_root.clone();

    for item in walk {
        let mut entry = match item {
            Ok(e) => e,
            Err(e) => {
                if issues.len() < MAX_ISSUES {
                    issues.push(ScanIssue {
                        path: e
                            .path()
                            .map(|p| strip_verbatim(&p.display().to_string()))
                            .unwrap_or_default(),
                        message: e.to_string(),
                    });
                }
                continue;
            }
        };

        let depth = entry.depth();
        // A junction/symlink root reports a symlink file_type even though
        // jwalk descends into it; treat it as the directory it resolves to
        // so its children get a valid parent.
        let is_dir = entry.file_type().is_dir() || (depth == 0 && root_is_dir);
        let is_symlink = entry.file_type().is_symlink() || entry.path_is_symlink();

        let name = if depth == 0 {
            display_root.clone()
        } else {
            entry.file_name().to_string_lossy().into_owned()
        };

        // Metadata was captured on the worker pool; the root entry (not part
        // of any read_dir batch) falls back to a direct call.
        let metadata = entry.client_state.take().or_else(|| entry.metadata().ok());
        let (size, modified, accessed, created, attributes) = match metadata {
            Some(md) => (
                if md.is_dir() { 0 } else { md.len() },
                to_unix(md.modified().ok()),
                to_unix(md.accessed().ok()),
                to_unix(md.created().ok()),
                file_attributes(&md),
            ),
            None => {
                if issues.len() < MAX_ISSUES {
                    issues.push(ScanIssue {
                        path: strip_verbatim(&entry.path().display().to_string()),
                        message: "metadata unavailable".into(),
                    });
                }
                (0, 0, 0, 0, 0)
            }
        };

        let parent = if depth == 0 {
            None
        } else {
            // jwalk can only yield an entry at depth d after its parent at
            // depth d-1. Guard anyway: if the parent was skipped (e.g. an
            // unreadable or oddly-typed root), record an issue over panicking.
            match parent_at_depth.get(depth - 1) {
                Some(&p) => Some(p),
                None => {
                    if issues.len() < MAX_ISSUES {
                        issues.push(ScanIssue {
                            path: strip_verbatim(&entry.path().display().to_string()),
                            message: "orphaned entry: parent directory was not scanned".into(),
                        });
                    }
                    continue;
                }
            }
        };

        let idx = nodes.len() as u32;
        if let Some(p) = parent {
            nodes[p as usize].child_count += 1;
        }
        if is_dir {
            if parent_at_depth.len() <= depth {
                parent_at_depth.resize(depth + 1, idx);
            }
            parent_at_depth[depth] = idx;
            last_dir = strip_verbatim(&entry.path().display().to_string());
        }

        nodes.push(FileNode {
            name,
            parent,
            size,
            is_dir,
            file_count: if is_dir { 0 } else { 1 },
            child_count: 0,
            modified,
            accessed,
            created,
            attributes,
            is_symlink,
        });

        entries_scanned += 1;
        if entries_scanned.is_multiple_of(PROGRESS_EVERY) {
            on_progress(&ScanProgress {
                entries_scanned,
                current_path: last_dir.clone(),
            });
        }
    }

    // Bottom-up aggregation: children always come after their parent in the
    // arena, so a single reverse pass rolls sizes and file counts up.
    for i in (1..nodes.len()).rev() {
        if let Some(p) = nodes[i].parent {
            let (size, count) = (nodes[i].size, nodes[i].file_count);
            let parent = &mut nodes[p as usize];
            parent.size += size;
            parent.file_count += count;
        }
    }

    Ok(ScanResult {
        root_path: display_root,
        nodes,
        issues,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

/// Unix seconds, signed: pre-1970 timestamps (e.g. zero FILETIME artifacts
/// dated 1601) come back negative rather than collapsing into the 0
/// "unavailable" sentinel, so age analysis still sees them as old.
fn to_unix(t: Option<SystemTime>) -> i64 {
    match t {
        None => 0,
        Some(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        },
    }
}

#[cfg(windows)]
fn file_attributes(md: &std::fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    md.file_attributes()
}

#[cfg(not(windows))]
fn file_attributes(_md: &std::fs::Metadata) -> u32 {
    0
}

/// Prefix absolute Windows paths with `\\?\` so paths longer than MAX_PATH
/// (260 chars) can be scanned.
#[cfg(windows)]
fn to_long_path(p: &Path) -> std::path::PathBuf {
    let s = p.display().to_string();
    if s.starts_with(r"\\?\") || s.starts_with(r"\\") || !p.is_absolute() {
        p.to_path_buf()
    } else {
        std::path::PathBuf::from(format!(r"\\?\{s}"))
    }
}

#[cfg(not(windows))]
fn to_long_path(p: &Path) -> std::path::PathBuf {
    p.to_path_buf()
}

/// Remove the `\\?\` prefix for display purposes.
pub fn strip_verbatim(s: &str) -> String {
    s.strip_prefix(r"\\?\").unwrap_or(s).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn scans_a_small_tree_with_correct_aggregation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/one.txt"), vec![0u8; 100]).unwrap();
        fs::write(root.join("a/b/two.txt"), vec![0u8; 250]).unwrap();
        fs::write(root.join("three.txt"), vec![0u8; 7]).unwrap();

        let result = scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let root_node = &result.nodes[0];
        assert!(root_node.is_dir);
        assert_eq!(root_node.size, 357);
        assert_eq!(root_node.file_count, 3);

        // Find "a" and verify recursive totals.
        let a = result
            .nodes
            .iter()
            .position(|n| n.name == "a")
            .expect("dir a present");
        assert_eq!(result.nodes[a].size, 350);
        assert_eq!(result.nodes[a].file_count, 2);
        assert_eq!(result.nodes[a].child_count, 2);

        // Path reconstruction round-trips.
        let two = result
            .nodes
            .iter()
            .position(|n| n.name == "two.txt")
            .unwrap();
        let path = result.full_path(two as u32);
        assert!(path.ends_with(&format!(
            "a{sep}b{sep}two.txt",
            sep = std::path::MAIN_SEPARATOR
        )));
    }

    #[test]
    fn missing_root_errors() {
        let err = scan(
            Path::new("Z:/definitely/not/here"),
            &ScanOptions::default(),
            |_| {},
        );
        assert!(err.is_err());
    }
}
