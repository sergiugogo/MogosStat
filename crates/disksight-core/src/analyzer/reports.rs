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

/// Largest files on the scanned tree, biggest first.
pub fn top_files(
    engine: &ProfileEngine,
    scan: &ScanResult,
    classified: &ClassifiedScan,
    limit: usize,
) -> Vec<TopFile> {
    let mut file_indices: Vec<u32> = scan
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| !n.is_dir)
        .map(|(i, _)| i as u32)
        .collect();
    file_indices.sort_by_key(|&i| std::cmp::Reverse(scan.nodes[i as usize].size));
    file_indices.truncate(limit);

    file_indices
        .into_iter()
        .map(|i| {
            let node = &scan.nodes[i as usize];
            let app_name = classified.matches[i as usize]
                .map(|m| engine.profile_of(m.compiled_idx).app.name.clone());
            TopFile {
                node: i,
                path: scan.full_path(i),
                size: node.size,
                classification: classified.classification(engine, i),
                app_name,
                accessed: node.accessed,
                modified: node.modified,
            }
        })
        .collect()
}
