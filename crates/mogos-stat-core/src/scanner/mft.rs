//! NTFS Master File Table scanner (spec F1, Phase 4): reads every file
//! record straight from the volume's MFT instead of walking directories,
//! which is dramatically faster for full-drive scans.
//!
//! Requires opening the raw volume (`\\.\C:`), which Windows only allows
//! for elevated processes; callers use [`super::scan_auto`], which falls
//! back to the parallel walker when this returns an error. Hardlinked
//! content appears once (under its first Win32 name), so nothing is
//! double-counted.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Instant;

use ntfs::structured_values::NtfsFileNamespace;
use ntfs::Ntfs;

use super::types::{FileNode, ScanError, ScanIssue, ScanProgress, ScanResult};
use crate::cleaner::forbidden::FILE_ATTRIBUTE_REPARSE_POINT;

const PROGRESS_EVERY: u64 = 65_536;
/// The MFT record number of the volume root directory.
const ROOT_RECORD: u64 = 5;

/// Raw volume handles demand sector-aligned reads (offset and length).
/// This adapter fulfills arbitrary reads by reading aligned spans.
struct SectorReader<R: Read + Seek> {
    inner: R,
    sector_size: u64,
    /// Logical position exposed to the consumer.
    position: u64,
    /// Reusable aligned scratch buffer.
    scratch: Vec<u8>,
}

impl<R: Read + Seek> SectorReader<R> {
    fn new(inner: R, sector_size: u64) -> Self {
        Self {
            inner,
            sector_size,
            position: 0,
            scratch: Vec::new(),
        }
    }
}

impl<R: Read + Seek> Read for SectorReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let aligned_start = self.position / self.sector_size * self.sector_size;
        let offset_in_span = (self.position - aligned_start) as usize;
        let span = (offset_in_span + buf.len()).div_ceil(self.sector_size as usize)
            * self.sector_size as usize;
        self.scratch.resize(span, 0);
        self.inner.seek(SeekFrom::Start(aligned_start))?;
        // Read the full aligned span; a short read at the end of the volume
        // still yields the bytes we need or errors out honestly.
        let mut filled = 0;
        while filled < span {
            match self.inner.read(&mut self.scratch[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        if filled < offset_in_span {
            return Ok(0);
        }
        let available = filled - offset_in_span;
        let n = available.min(buf.len());
        buf[..n].copy_from_slice(&self.scratch[offset_in_span..offset_in_span + n]);
        self.position += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for SectorReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.position = match pos {
            SeekFrom::Start(offset) => offset,
            SeekFrom::Current(delta) => (self.position as i64 + delta).max(0) as u64,
            SeekFrom::End(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "SeekFrom::End is not supported on raw volumes",
                ))
            }
        };
        Ok(self.position)
    }
}

/// One decoded MFT record, before tree assembly.
pub(crate) struct RawEntry {
    pub name: String,
    pub parent: u64,
    pub is_dir: bool,
    pub size: u64,
    pub modified: i64,
    pub accessed: i64,
    pub created: i64,
    pub attributes: u32,
}

/// 100ns intervals since 1601-01-01 -> unix seconds (signed).
fn nt_to_unix(nt: u64) -> i64 {
    (nt / 10_000_000) as i64 - 11_644_473_600
}

/// `Some("C:\\")` when the path IS a drive root, `None` otherwise
/// (subtree scans use the walker; the MFT covers whole volumes).
pub fn drive_root_of(path: &Path) -> Option<PathBuf> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    let is_root = (bytes.len() == 2 && bytes[1] == b':')
        || (bytes.len() == 3 && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/'));
    if is_root && bytes[0].is_ascii_alphabetic() {
        Some(PathBuf::from(format!("{}:\\", bytes[0] as char)))
    } else {
        None
    }
}

/// Scan a whole volume by reading its MFT. `drive_root` must come from
/// [`drive_root_of`]. Errors (no elevation, not NTFS) mean "use the walker".
pub fn scan_mft(
    drive_root: &Path,
    on_progress: &mut dyn FnMut(&ScanProgress),
) -> Result<ScanResult, ScanError> {
    let started = Instant::now();
    let display_root = drive_root.display().to_string();
    let letter = display_root
        .chars()
        .next()
        .ok_or_else(|| ScanError::NotFound(display_root.clone()))?;

    let volume = std::fs::OpenOptions::new()
        .read(true)
        .open(format!(r"\\.\{letter}:"))?;
    let mut fs = SectorReader::new(volume, 4096);
    let mut ntfs = Ntfs::new(&mut fs).map_err(io_err)?;
    ntfs.read_upcase_table(&mut fs).map_err(io_err)?;

    // Record count = $MFT's data length / record size.
    let mft = ntfs.file(&mut fs, 0).map_err(io_err)?;
    let mft_data = mft
        .data(&mut fs, "")
        .ok_or_else(|| io_str("$MFT has no data attribute"))?
        .map_err(io_err)?;
    let record_count = mft_data.to_attribute().map_err(io_err)?.value_length()
        / u64::from(ntfs.file_record_size());

    let mut entries: HashMap<u64, RawEntry> = HashMap::with_capacity(record_count as usize / 2);
    let mut issues: Vec<ScanIssue> = Vec::new();

    for record in 0..record_count {
        if record.is_multiple_of(PROGRESS_EVERY) && record > 0 {
            on_progress(&ScanProgress {
                entries_scanned: record,
                current_path: format!("MFT record {record} of {record_count}"),
            });
        }
        let Ok(file) = ntfs.file(&mut fs, record) else {
            continue; // unused or damaged record: normal
        };
        // Pick the best filename: Win32 first, POSIX next; a DOS-only name
        // means the record also has a Win32 one elsewhere or is a metafile.
        let name_attr = file
            .name(&mut fs, Some(NtfsFileNamespace::Win32), None)
            .or_else(|| file.name(&mut fs, Some(NtfsFileNamespace::Win32AndDos), None))
            .or_else(|| file.name(&mut fs, Some(NtfsFileNamespace::Posix), None));
        let Some(Ok(name_attr)) = name_attr else {
            continue;
        };
        let Ok(name) = name_attr.name().to_string() else {
            continue; // unconvertible UTF-16 in a filename: skip the record
        };
        let parent = name_attr.parent_directory_reference().file_record_number();

        // Skip NTFS metafiles ($MFT, $Bitmap, ...) but keep the root.
        if record != ROOT_RECORD && record < 24 && name.starts_with('$') {
            continue;
        }

        let info = match file.info() {
            Ok(info) => info,
            Err(e) => {
                if issues.len() < 10_000 {
                    issues.push(ScanIssue {
                        path: name.clone(),
                        message: format!("record {record}: {e}"),
                    });
                }
                continue;
            }
        };
        let is_dir = file.is_directory();
        let size = if is_dir {
            0
        } else {
            file.data(&mut fs, "")
                .and_then(|d| d.ok())
                .and_then(|d| d.to_attribute().ok().map(|a| a.value_length()))
                .unwrap_or(0)
        };

        entries.insert(
            record,
            RawEntry {
                name,
                parent,
                is_dir,
                size,
                modified: nt_to_unix(info.modification_time().nt_timestamp()),
                accessed: nt_to_unix(info.access_time().nt_timestamp()),
                created: nt_to_unix(info.creation_time().nt_timestamp()),
                attributes: info.file_attributes().bits(),
            },
        );
    }

    let mut result = assemble(entries, &display_root, issues);
    result.duration_ms = started.elapsed().as_millis() as u64;
    Ok(result)
}

fn io_err(e: ntfs::NtfsError) -> ScanError {
    ScanError::Io(std::io::Error::other(e.to_string()))
}

fn io_str(message: &str) -> ScanError {
    ScanError::Io(std::io::Error::other(message.to_string()))
}

/// Assemble decoded records into the DFS-ordered arena every other part of
/// the engine expects. Orphans (records whose parent chain never reaches
/// the root, e.g. children of deleted directories) are dropped.
pub(crate) fn assemble(
    entries: HashMap<u64, RawEntry>,
    display_root: &str,
    mut issues: Vec<ScanIssue>,
) -> ScanResult {
    let mut children: HashMap<u64, Vec<u64>> = HashMap::new();
    for (&record, entry) in &entries {
        if record != ROOT_RECORD {
            children.entry(entry.parent).or_default().push(record);
        }
    }
    // Deterministic order regardless of MFT layout.
    for kids in children.values_mut() {
        kids.sort_unstable();
    }

    let mut nodes: Vec<FileNode> = Vec::with_capacity(entries.len());
    let root_entry = entries.get(&ROOT_RECORD);
    nodes.push(FileNode {
        name: display_root.to_string(),
        parent: None,
        size: 0,
        is_dir: true,
        file_count: 0,
        child_count: 0,
        modified: root_entry.map(|e| e.modified).unwrap_or(0),
        accessed: root_entry.map(|e| e.accessed).unwrap_or(0),
        created: root_entry.map(|e| e.created).unwrap_or(0),
        attributes: 0,
        is_symlink: false,
    });

    // Iterative DFS so a deep tree cannot overflow the stack.
    let mut stack: Vec<(u64, u32)> = children
        .get(&ROOT_RECORD)
        .map(|kids| kids.iter().rev().map(|&k| (k, 0u32)).collect())
        .unwrap_or_default();
    let mut reachable = 1u64;

    while let Some((record, parent_idx)) = stack.pop() {
        let Some(entry) = entries.get(&record) else {
            continue;
        };
        let idx = nodes.len() as u32;
        nodes[parent_idx as usize].child_count += 1;
        nodes.push(FileNode {
            name: entry.name.clone(),
            parent: Some(parent_idx),
            size: entry.size,
            is_dir: entry.is_dir,
            file_count: if entry.is_dir { 0 } else { 1 },
            child_count: 0,
            modified: entry.modified,
            accessed: entry.accessed,
            created: entry.created,
            attributes: entry.attributes,
            // The MFT has no lstat to consult, but the record's attributes
            // carry the reparse bit. Deriving it here (rather than leaving
            // it false) keeps the cleaner's junction refusal working on the
            // MFT fast path, not just the walker path.
            is_symlink: entry.attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0,
        });
        reachable += 1;
        if entry.is_dir {
            if let Some(kids) = children.get(&record) {
                for &kid in kids.iter().rev() {
                    stack.push((kid, idx));
                }
            }
        }
    }

    let orphans = entries.len() as u64 + 1 - reachable;
    if orphans > 0 {
        issues.push(ScanIssue {
            path: display_root.to_string(),
            message: format!("{orphans} MFT records unreachable from the root (deleted parents)"),
        });
    }

    // Same bottom-up aggregation as the walker.
    for i in (1..nodes.len()).rev() {
        if let Some(p) = nodes[i].parent {
            let (size, count) = (nodes[i].size, nodes[i].file_count);
            let parent = &mut nodes[p as usize];
            parent.size += size;
            parent.file_count += count;
        }
    }

    ScanResult {
        root_path: display_root.to_string(),
        nodes,
        issues,
        duration_ms: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, parent: u64, is_dir: bool, size: u64) -> RawEntry {
        RawEntry {
            name: name.into(),
            parent,
            is_dir,
            size,
            modified: 1,
            accessed: 2,
            created: 3,
            attributes: 0,
        }
    }

    #[test]
    fn assembles_a_tree_with_aggregation_and_drops_orphans() {
        let mut entries = HashMap::new();
        entries.insert(ROOT_RECORD, entry(".", ROOT_RECORD, true, 0));
        entries.insert(100, entry("Users", ROOT_RECORD, true, 0));
        entries.insert(101, entry("readme.txt", 100, false, 50));
        entries.insert(102, entry("data.bin", 100, false, 150));
        entries.insert(103, entry("Windows", ROOT_RECORD, true, 0));
        entries.insert(104, entry("notepad.exe", 103, false, 300));
        // Orphan: parent record 999 does not exist.
        entries.insert(105, entry("ghost.tmp", 999, false, 999_999));

        let result = assemble(entries, "C:\\", Vec::new());
        assert_eq!(result.nodes[0].name, "C:\\");
        assert_eq!(result.nodes[0].size, 500, "orphan bytes excluded");
        assert_eq!(result.nodes[0].file_count, 3);
        assert_eq!(result.nodes[0].child_count, 2);

        let users = result.nodes.iter().position(|n| n.name == "Users").unwrap();
        assert_eq!(result.nodes[users].size, 200);
        assert_eq!(result.nodes[users].file_count, 2);

        // DFS ordering invariant: parents precede children.
        for (i, node) in result.nodes.iter().enumerate() {
            if let Some(p) = node.parent {
                assert!((p as usize) < i);
            }
        }
        // The orphan was reported.
        assert!(result
            .issues
            .iter()
            .any(|i| i.message.contains("unreachable")));
        // Path reconstruction works on the assembled arena.
        let exe = result
            .nodes
            .iter()
            .position(|n| n.name == "notepad.exe")
            .unwrap() as u32;
        assert_eq!(result.full_path(exe), "C:\\Windows\\notepad.exe");
    }

    /// The reparse bit must survive assembly: the cleaner refuses junctions
    /// on the strength of it, and the MFT path has no lstat to fall back on.
    #[test]
    fn reparse_points_are_flagged_as_symlinks() {
        let mut entries = HashMap::new();
        entries.insert(ROOT_RECORD, entry(".", ROOT_RECORD, true, 0));
        entries.insert(100, entry("plain", ROOT_RECORD, true, 0));
        let mut junction = entry("junction", ROOT_RECORD, true, 0);
        junction.attributes = FILE_ATTRIBUTE_REPARSE_POINT;
        entries.insert(101, junction);

        let result = assemble(entries, "C:\\", Vec::new());
        let plain = result.nodes.iter().find(|n| n.name == "plain").unwrap();
        let link = result.nodes.iter().find(|n| n.name == "junction").unwrap();
        assert!(!plain.is_symlink);
        assert!(link.is_symlink, "reparse bit must set is_symlink");
    }

    #[test]
    fn drive_root_detection() {
        assert!(drive_root_of(Path::new("C:\\")).is_some());
        assert!(drive_root_of(Path::new("d:/")).is_some());
        assert!(drive_root_of(Path::new("C:")).is_some());
        assert!(drive_root_of(Path::new("C:\\Users")).is_none());
        assert!(drive_root_of(Path::new("\\\\server\\share")).is_none());
    }
}
