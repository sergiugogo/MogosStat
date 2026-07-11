//! Duplicate file finder (spec F9), three phases so almost no file is ever
//! fully read: group by size, then by a head+tail sample, then confirm with
//! a full SHA-256. Hashing runs on the rayon pool.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rayon::prelude::*;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::scanner::types::ScanResult;

const SAMPLE_BYTES: usize = 4096;
/// Report progress every N hashed files.
const PROGRESS_EVERY: u64 = 32;

/// Grouping key for phase 2: exact size plus head+tail sample.
type SampleKey = (u64, [u8; SAMPLE_BYTES * 2]);
/// A candidate file: arena index plus its full path.
type FileRef = (u32, String);

pub struct DuplicateOptions {
    /// Files smaller than this are ignored (default 1 MiB): thousands of
    /// tiny identical files are usually by design, not waste.
    pub min_size: u64,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        Self {
            min_size: 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateFile {
    pub node: u32,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateSet {
    /// Size of each copy in bytes.
    pub size: u64,
    /// Bytes reclaimable by keeping one copy: size * (copies - 1).
    pub wasted: u64,
    pub sha256: String,
    /// Copies, ordered so the first entry is the suggested keeper (paths in
    /// throwaway locations like Downloads or Temp sort last).
    pub files: Vec<DuplicateFile>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct DuplicateProgress {
    pub hashed: u64,
    pub total: u64,
}

/// Duplicate-by-design or protected locations that would only produce
/// noise: OS component stores, installed program files.
fn excluded(path_lower: &str) -> bool {
    [
        "\\windows\\",
        "\\program files",
        "\\$recycle.bin",
        "\\diskSight\\quarantine",
    ]
    .iter()
    .any(|seg| path_lower.contains(&seg.to_lowercase()))
}

/// Prefer keeping copies that live in deliberate locations; Downloads,
/// Temp, and cache folders sort last (best candidates for removal).
fn keeper_penalty(path_lower: &str) -> u32 {
    let mut penalty = 0;
    for (seg, cost) in [
        ("\\downloads\\", 2u32),
        ("\\temp\\", 3),
        ("\\tmp\\", 3),
        ("\\cache", 2),
        ("\\appdata\\", 1),
    ] {
        if path_lower.contains(seg) {
            penalty += cost;
        }
    }
    penalty
}

fn sample_of(path: &Path, size: u64) -> std::io::Result<[u8; SAMPLE_BYTES * 2]> {
    let mut file = std::fs::File::open(path)?;
    let mut buf = [0u8; SAMPLE_BYTES * 2];
    let head = file.read(&mut buf[..SAMPLE_BYTES])?;
    if size > (SAMPLE_BYTES * 2) as u64 {
        file.seek(SeekFrom::End(-(SAMPLE_BYTES as i64)))?;
        file.read_exact(&mut buf[SAMPLE_BYTES..])?;
    } else if head < SAMPLE_BYTES {
        // Whole file fit into the head read; tail half stays zeroed and is
        // identical for files of equal size, which is all that matters.
    }
    Ok(buf)
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Find confirmed duplicate sets, largest waste first.
/// `on_progress` receives (hashed, total) counts from the hashing phases.
pub fn find_duplicates(
    scan: &ScanResult,
    options: &DuplicateOptions,
    on_progress: impl Fn(DuplicateProgress) + Sync,
) -> Vec<DuplicateSet> {
    // Phase 1: group candidate files by exact size.
    let mut by_size: HashMap<u64, Vec<u32>> = HashMap::new();
    for (i, node) in scan.nodes.iter().enumerate() {
        if node.is_dir || node.is_symlink || node.size < options.min_size.max(1) {
            continue;
        }
        by_size.entry(node.size).or_default().push(i as u32);
    }

    let candidates: Vec<(u32, u64, String)> = by_size
        .into_values()
        .filter(|nodes| nodes.len() > 1)
        .flatten()
        .filter_map(|idx| {
            let path = scan.full_path(idx);
            if excluded(&path.to_lowercase()) {
                None
            } else {
                Some((idx, scan.nodes[idx as usize].size, path))
            }
        })
        .collect();

    let total = candidates.len() as u64 * 2; // two hashing phases
    let hashed = AtomicU64::new(0);
    let tick = |count: &AtomicU64| {
        let n = count.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_multiple_of(PROGRESS_EVERY) || n == total {
            on_progress(DuplicateProgress { hashed: n, total });
        }
    };

    // Phase 2: head+tail sample. Unreadable (locked) files drop out here.
    let sampled: Vec<(SampleKey, FileRef)> = candidates
        .par_iter()
        .filter_map(|(idx, size, path)| {
            let sample = sample_of(Path::new(path), *size).ok()?;
            tick(&hashed);
            Some(((*size, sample), (*idx, path.clone())))
        })
        .collect();

    let mut by_sample: HashMap<SampleKey, Vec<FileRef>> = HashMap::new();
    for (key, value) in sampled {
        by_sample.entry(key).or_default().push(value);
    }

    // Phase 3: full SHA-256 for groups that survived the sample.
    let survivors: Vec<(u64, Vec<FileRef>)> = by_sample
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|((size, _), files)| (size, files))
        .collect();

    let confirmed: Vec<(u64, String, u32, String)> = survivors
        .par_iter()
        .flat_map(|(size, files)| {
            files
                .par_iter()
                .filter_map(|(idx, path)| {
                    let digest = sha256_of(Path::new(path)).ok()?;
                    tick(&hashed);
                    Some((*size, digest, *idx, path.clone()))
                })
                .collect::<Vec<_>>()
        })
        .collect();

    let mut by_digest: HashMap<(u64, String), Vec<DuplicateFile>> = HashMap::new();
    for (size, digest, node, path) in confirmed {
        by_digest
            .entry((size, digest))
            .or_default()
            .push(DuplicateFile { node, path });
    }

    let mut sets: Vec<DuplicateSet> = by_digest
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|((size, sha256), mut files)| {
            files.sort_by_key(|f| keeper_penalty(&f.path.to_lowercase()));
            DuplicateSet {
                size,
                wasted: size * (files.len() as u64 - 1),
                sha256,
                files,
            }
        })
        .collect();
    sets.sort_by_key(|s| std::cmp::Reverse(s.wasted));
    sets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::walker::{scan as walk, ScanOptions};
    use std::fs;

    #[test]
    fn finds_confirmed_duplicates_and_suggests_the_keeper() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("Documents")).unwrap();
        fs::create_dir_all(root.join("Downloads")).unwrap();

        let payload = vec![7u8; 4096];
        fs::write(root.join("Documents/report.pdf"), &payload).unwrap();
        fs::write(root.join("Downloads/report (1).pdf"), &payload).unwrap();
        // Same size, different content: must NOT be reported.
        let mut other = payload.clone();
        other[100] = 8;
        fs::write(root.join("Downloads/other.pdf"), &other).unwrap();
        // Unique file.
        fs::write(root.join("unique.bin"), vec![1u8; 5000]).unwrap();

        let result = walk(root, &ScanOptions::default(), |_| {}).unwrap();
        let sets = find_duplicates(&result, &DuplicateOptions { min_size: 1 }, |_| {});

        assert_eq!(sets.len(), 1, "exactly one confirmed set");
        let set = &sets[0];
        assert_eq!(set.files.len(), 2);
        assert_eq!(set.size, 4096);
        assert_eq!(set.wasted, 4096);
        // The Documents copy is the suggested keeper (first).
        assert!(set.files[0].path.contains("Documents"));
        assert!(set.files[1].path.contains("Downloads"));
    }

    #[test]
    fn respects_min_size() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.txt"), b"same-small").unwrap();
        fs::write(root.join("b.txt"), b"same-small").unwrap();

        let result = walk(root, &ScanOptions::default(), |_| {}).unwrap();
        let sets = find_duplicates(
            &result,
            &DuplicateOptions {
                min_size: 1024 * 1024,
            },
            |_| {},
        );
        assert!(sets.is_empty());
    }
}
