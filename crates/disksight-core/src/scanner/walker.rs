//! Parallel directory walker built on jwalk.
//!
//! This is the fallback (non-MFT) scan path from the spec. jwalk reads
//! directories on a rayon thread pool but yields entries to the consumer in
//! depth-first order, which lets us assign parent indices with a simple
//! per-depth table and aggregate directory sizes in one reverse pass.

use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use jwalk::WalkDir;

use super::types::{FileNode, ScanError, ScanIssue, ScanProgress, ScanResult};

const MAX_ISSUES: usize = 10_000;
const PROGRESS_EVERY: u64 = 4_096;

#[derive(Default)]
pub struct ScanOptions {
    /// Follow symlinks/junctions into their targets. Default false so that
    /// linked content is never double-counted.
    pub follow_links: bool,
    /// Worker threads for directory reading; 0 uses jwalk's default.
    pub threads: usize,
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
    let display_root = strip_verbatim(&root.display().to_string());
    let walk_root = to_long_path(root);

    let mut walk = WalkDir::new(&walk_root)
        .skip_hidden(false)
        .follow_links(opts.follow_links)
        .sort(false);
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
        let entry = match item {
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
        let is_dir = entry.file_type().is_dir();
        let is_symlink = entry.file_type().is_symlink() || entry.path_is_symlink();

        let name = if depth == 0 {
            display_root.clone()
        } else {
            entry.file_name().to_string_lossy().into_owned()
        };

        let (size, modified, accessed, created, attributes) = match entry.metadata() {
            Ok(md) => (
                if md.is_dir() { 0 } else { md.len() },
                to_unix(md.modified().ok()),
                to_unix(md.accessed().ok()),
                to_unix(md.created().ok()),
                file_attributes(&md),
            ),
            Err(e) => {
                if issues.len() < MAX_ISSUES {
                    issues.push(ScanIssue {
                        path: strip_verbatim(&entry.path().display().to_string()),
                        message: format!("metadata unavailable: {e}"),
                    });
                }
                (0, 0, 0, 0, 0)
            }
        };

        let parent = if depth == 0 {
            None
        } else {
            // jwalk can only yield an entry at depth d after its parent at
            // depth d-1, so this lookup is always populated.
            Some(parent_at_depth[depth - 1])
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

fn to_unix(t: Option<SystemTime>) -> i64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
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
