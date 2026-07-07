use serde::Serialize;

/// A single file or directory in the scanned tree.
///
/// Nodes are stored in a flat arena (`ScanResult::nodes`) in depth-first
/// order, so a node's parent always has a smaller index than the node itself.
/// This makes bottom-up size aggregation and top-down classification simple
/// linear passes.
#[derive(Debug, Clone, Serialize)]
pub struct FileNode {
    /// File name only (the root node holds the full display path instead).
    pub name: String,
    /// Index of the parent node in the arena; `None` for the root.
    pub parent: Option<u32>,
    /// File size in bytes. For directories, the recursive total after
    /// aggregation.
    pub size: u64,
    pub is_dir: bool,
    /// Recursive file count for directories, 1 for files.
    pub file_count: u64,
    /// Number of direct children (directories only).
    pub child_count: u32,
    /// Unix timestamps in seconds; 0 when unavailable.
    pub modified: i64,
    pub accessed: i64,
    pub created: i64,
    /// Raw Windows file attributes (FILE_ATTRIBUTE_*); 0 on other platforms.
    pub attributes: u32,
    pub is_symlink: bool,
}

pub const ATTR_HIDDEN: u32 = 0x2;
pub const ATTR_SYSTEM: u32 = 0x4;
pub const ATTR_READONLY: u32 = 0x1;
pub const ATTR_COMPRESSED: u32 = 0x800;
pub const ATTR_SPARSE: u32 = 0x200;

#[derive(Debug, Clone, Serialize)]
pub struct ScanIssue {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanResult {
    /// Display form of the scanned root (without any `\\?\` prefix).
    pub root_path: String,
    /// Flat arena of nodes in depth-first order; index 0 is the root.
    pub nodes: Vec<FileNode>,
    /// Directories or files that could not be read (permissions, locks, ...).
    pub issues: Vec<ScanIssue>,
    pub duration_ms: u64,
}

impl ScanResult {
    /// Reconstruct the full path of a node by walking the parent chain.
    pub fn full_path(&self, idx: u32) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let mut cur = Some(idx);
        while let Some(i) = cur {
            let node = &self.nodes[i as usize];
            parts.push(&node.name);
            cur = node.parent;
        }
        parts.reverse();
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 && !out.ends_with(std::path::MAIN_SEPARATOR) {
                out.push(std::path::MAIN_SEPARATOR);
            }
            out.push_str(part);
        }
        out
    }

    /// Direct children of a node, as arena indices.
    pub fn children_of(&self, idx: u32) -> Vec<u32> {
        // Children of `idx` all appear after it in DFS order; scanning the
        // whole arena per call would be O(n), so callers that need repeated
        // lookups should use `build_child_index` instead. This helper is fine
        // for one-off queries.
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.parent == Some(idx))
            .map(|(i, _)| i as u32)
            .collect()
    }

    /// Build a child adjacency list for the whole tree in one pass.
    pub fn build_child_index(&self) -> Vec<Vec<u32>> {
        let mut index: Vec<Vec<u32>> = vec![Vec::new(); self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(p) = node.parent {
                index[p as usize].push(i as u32);
            }
        }
        index
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanProgress {
    pub entries_scanned: u64,
    pub current_path: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("path does not exist: {0}")]
    NotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
