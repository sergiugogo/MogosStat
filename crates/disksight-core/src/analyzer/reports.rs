//! Aggregated views over a classified scan: per-rule recommendation groups,
//! per-app totals, classification summary, and largest-files listing.

use std::collections::HashMap;

use serde::Serialize;

use crate::analyzer::classifier::ClassifiedScan;
use crate::profiles::{Classification, Confidence, ProfileEngine, RuleCategory};
use crate::scanner::types::ScanResult;

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub root_path: String,
    pub total_size: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub safe_size: u64,
    pub caution_size: u64,
    pub keep_size: u64,
    pub unknown_size: u64,
    pub issue_count: u64,
    pub duration_ms: u64,
}

/// One deletable/reviewable group: all files matched by a single profile
/// rule, e.g. "Google Chrome, HTTP cache".
#[derive(Debug, Clone, Serialize)]
pub struct RecommendationGroup {
    pub app_id: String,
    pub app_name: String,
    pub classification: Classification,
    pub category: RuleCategory,
    pub description: String,
    pub consequences: Option<String>,
    pub regeneration: Option<String>,
    pub typical_size: Option<String>,
    pub confidence: Confidence,
    pub source: Option<String>,
    pub pattern: String,
    pub total_size: u64,
    pub file_count: u64,
    /// Arena indices of the top-level matched nodes (dirs matched as a
    /// whole appear once, not once per contained file).
    pub top_nodes: Vec<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TopFile {
    pub node: u32,
    pub path: String,
    pub size: u64,
    pub classification: Classification,
    /// True when no profile rule matched; such files report `Keep` but the
    /// UI must present them as "unknown", not as a deliberate keep.
    pub unknown: bool,
    pub app_name: Option<String>,
    pub accessed: i64,
    pub modified: i64,
}

/// Classification totals. Files count toward exactly one bucket; directory
/// nodes are skipped (their bytes are already represented by their files).
pub fn summarize(
    engine: &ProfileEngine,
    scan: &ScanResult,
    classified: &ClassifiedScan,
) -> Summary {
    let mut safe = 0u64;
    let mut caution = 0u64;
    let mut keep = 0u64;
    let mut unknown = 0u64;
    let mut files = 0u64;
    let mut dirs = 0u64;

    for (i, node) in scan.nodes.iter().enumerate() {
        if node.is_dir {
            dirs += 1;
            continue;
        }
        files += 1;
        if classified.is_unknown(i as u32) {
            unknown += node.size;
        } else {
            match classified.classification(engine, i as u32) {
                Classification::Safe => safe += node.size,
                Classification::Caution => caution += node.size,
                Classification::Keep => keep += node.size,
            }
        }
    }

    Summary {
        root_path: scan.root_path.clone(),
        total_size: scan.nodes.first().map(|n| n.size).unwrap_or(0),
        total_files: files,
        total_dirs: dirs,
        safe_size: safe,
        caution_size: caution,
        keep_size: keep,
        unknown_size: unknown,
        issue_count: scan.issues.len() as u64,
        duration_ms: scan.duration_ms,
    }
}

/// Group matched files by rule, producing the Recommendations view.
pub fn recommendation_groups(
    engine: &ProfileEngine,
    scan: &ScanResult,
    classified: &ClassifiedScan,
) -> Vec<RecommendationGroup> {
    struct Acc {
        size: u64,
        files: u64,
        top_nodes: Vec<u32>,
    }
    let mut acc: HashMap<u32, Acc> = HashMap::new();

    for (i, node) in scan.nodes.iter().enumerate() {
        let Some(m) = classified.matches[i] else {
            continue;
        };
        let entry = acc.entry(m.compiled_idx).or_insert(Acc {
            size: 0,
            files: 0,
            top_nodes: Vec::new(),
        });
        if !node.is_dir {
            entry.size += node.size;
            entry.files += 1;
        }
        // A node is a "top" node for its rule when its parent isn't part of
        // the same rule, i.e. it is the root of a matched subtree.
        let parent_same_rule = node.parent.is_some_and(|p| {
            classified.matches[p as usize].is_some_and(|pm| pm.compiled_idx == m.compiled_idx)
        });
        if !parent_same_rule && entry.top_nodes.len() < 100 {
            entry.top_nodes.push(i as u32);
        }
    }

    let mut groups: Vec<RecommendationGroup> = acc
        .into_iter()
        .map(|(compiled_idx, a)| {
            let rule = engine.rule(compiled_idx);
            let profile = engine.profile_of(compiled_idx);
            RecommendationGroup {
                app_id: profile.app.id.clone(),
                app_name: profile.app.name.clone(),
                classification: rule.classification,
                category: rule.category,
                description: rule.description.clone(),
                consequences: rule.consequences.clone(),
                regeneration: rule.regeneration.clone(),
                typical_size: rule.typical_size.clone(),
                confidence: rule.confidence,
                source: rule.source.clone(),
                pattern: rule.pattern.clone(),
                total_size: a.size,
                file_count: a.files,
                top_nodes: a.top_nodes,
            }
        })
        .filter(|g| g.file_count > 0)
        .collect();

    groups.sort_by(|a, b| {
        a.classification
            .cmp(&b.classification) // Safe first
            .then(b.total_size.cmp(&a.total_size)) // then biggest first
    });
    groups
}

/// Risk bucket selector for [`FileQuery`]. `Unknown` selects unmatched
/// files specifically (which display as "keep" but have no rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskFilter {
    All,
    Safe,
    Caution,
    Keep,
    Unknown,
}

/// A filtered file listing over the whole scan (not just the biggest N).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct FileQuery {
    /// Case-insensitive substring matched against file name, full path, or
    /// owning app name.
    #[serde(default)]
    pub path_contains: Option<String>,
    #[serde(default = "risk_all")]
    pub risk: RiskFilter,
    #[serde(default)]
    pub min_size: u64,
    /// Only files whose age timestamp is older than this many days; 0 = any.
    #[serde(default)]
    pub min_age_days: u32,
    /// Age from the modified time instead of last-access. Used when NTFS
    /// last-access updates are disabled on the machine (the timestamps would
    /// otherwise make everything look ancient).
    #[serde(default)]
    pub age_from_modified: bool,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn risk_all() -> RiskFilter {
    RiskFilter::All
}

fn default_limit() -> usize {
    500
}

/// Query files across the whole arena, biggest first.
pub fn query_files(
    engine: &ProfileEngine,
    scan: &ScanResult,
    classified: &ClassifiedScan,
    query: &FileQuery,
) -> Vec<TopFile> {
    let needle = query
        .path_contains
        .as_deref()
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let age_cutoff = now - i64::from(query.min_age_days) * 86_400;

    // For text search, directory paths are built once per directory (the
    // arena is DFS-ordered, parents first) and file paths assembled into one
    // reused buffer: no per-file allocation on a 500k-node scan.
    let mut dir_paths: Vec<Option<String>> = if needle.is_some() {
        vec![None; scan.nodes.len()]
    } else {
        Vec::new()
    };
    let mut path_buf = String::new();

    let mut hits: Vec<u32> = Vec::new();
    for (i, node) in scan.nodes.iter().enumerate() {
        if needle.is_some() && node.is_dir {
            dir_paths[i] = Some(match node.parent {
                None => crate::profiles::matcher::normalize(&scan.root_path),
                Some(p) => {
                    let parent = dir_paths[p as usize].as_deref().unwrap_or_default();
                    if parent.ends_with('/') {
                        format!("{parent}{}", node.name)
                    } else {
                        format!("{parent}/{}", node.name)
                    }
                }
            });
        }
        if node.is_dir || node.size < query.min_size {
            continue;
        }
        let idx = i as u32;

        let class = if classified.is_unknown(idx) {
            None
        } else {
            Some(classified.classification(engine, idx))
        };
        let matches_risk = match query.risk {
            RiskFilter::All => true,
            RiskFilter::Unknown => class.is_none(),
            RiskFilter::Safe => class == Some(Classification::Safe),
            RiskFilter::Caution => class == Some(Classification::Caution),
            RiskFilter::Keep => class == Some(Classification::Keep),
        };
        if !matches_risk {
            continue;
        }

        if query.min_age_days > 0 {
            let mut t = if query.age_from_modified {
                node.modified
            } else {
                node.accessed
            };
            if t == 0 {
                t = node.modified; // fall back when the timestamp is missing
            }
            // t == 0 means genuinely unknown; negative values are valid
            // pre-1970 timestamps and count as old.
            if t == 0 || t >= age_cutoff {
                continue;
            }
        }

        if let Some(n) = &needle {
            path_buf.clear();
            if let Some(p) = node.parent {
                let parent = dir_paths[p as usize].as_deref().unwrap_or_default();
                path_buf.push_str(parent);
                if !parent.ends_with('/') {
                    path_buf.push('/');
                }
            }
            // The root node's name already holds the full display path, so a
            // parentless file (single-file scan) needs no prefix.
            path_buf.push_str(&node.name);
            let app_hit = classified.matches[i]
                .is_some_and(|m| contains_ci(&engine.profile_of(m.compiled_idx).app.name, n));
            if !app_hit && !contains_ci(&path_buf, n) {
                continue;
            }
        }

        hits.push(idx);
    }

    hits.sort_by_key(|&i| std::cmp::Reverse(scan.nodes[i as usize].size));
    hits.truncate(query.limit.clamp(1, 5000));
    hits.into_iter()
        .map(|i| to_top_file(engine, scan, classified, i))
        .collect()
}

/// Case-insensitive substring search without allocating per call. The
/// needle is already lowercased; pure-ASCII needles use a byte-window scan,
/// anything else falls back to a Unicode lowercase of the haystack.
fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        return h
            .windows(n.len())
            .any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b));
    }
    haystack.to_lowercase().contains(needle_lower)
}

/// Largest files on the scanned tree, biggest first.
pub fn top_files(
    engine: &ProfileEngine,
    scan: &ScanResult,
    classified: &ClassifiedScan,
    limit: usize,
) -> Vec<TopFile> {
    query_files(
        engine,
        scan,
        classified,
        &FileQuery {
            path_contains: None,
            risk: RiskFilter::All,
            min_size: 0,
            min_age_days: 0,
            age_from_modified: false,
            limit,
        },
    )
}

fn to_top_file(
    engine: &ProfileEngine,
    scan: &ScanResult,
    classified: &ClassifiedScan,
    i: u32,
) -> TopFile {
    let node = &scan.nodes[i as usize];
    let app_name =
        classified.matches[i as usize].map(|m| engine.profile_of(m.compiled_idx).app.name.clone());
    TopFile {
        node: i,
        path: scan.full_path(i),
        size: node.size,
        classification: classified.classification(engine, i),
        unknown: classified.is_unknown(i),
        app_name,
        accessed: node.accessed,
        modified: node.modified,
    }
}
