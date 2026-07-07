//! Maps every scanned node to an app-profile rule (or to the "unknown ->
//! keep" default mandated by the safety rules).

use crate::profiles::{matcher::normalize, Classification, ProfileEngine};
use crate::scanner::types::ScanResult;

#[derive(Debug, Clone, Copy)]
pub struct MatchInfo {
    /// Index into `ProfileEngine::rules`.
    pub compiled_idx: u32,
    /// True when the node didn't match a rule itself but sits under a
    /// directory that did (so it belongs to the same app/category).
    pub inherited: bool,
}

pub struct ClassifiedScan {
    /// One entry per node in `ScanResult::nodes`; `None` = unknown (keep).
    pub matches: Vec<Option<MatchInfo>>,
}

impl ClassifiedScan {
    /// Effective classification of a node. Unknown files default to `Keep`
    ///, never `Safe` (hard rule #4).
    pub fn classification(&self, engine: &ProfileEngine, idx: u32) -> Classification {
        match self.matches[idx as usize] {
            Some(m) => engine.rule(m.compiled_idx).classification,
            None => Classification::Keep,
        }
    }

    pub fn is_unknown(&self, idx: u32) -> bool {
        self.matches[idx as usize].is_none()
    }
}

pub struct Classifier;

impl Classifier {
    /// Classify every node. Runs in a single top-down pass: because the
    /// arena is in DFS order, a parent's match is always computed before its
    /// children, letting children inherit attribution cheaply.
    pub fn classify(engine: &ProfileEngine, scan: &ScanResult) -> ClassifiedScan {
        let n = scan.nodes.len();
        let mut matches: Vec<Option<MatchInfo>> = vec![None; n];
        // Normalized full path per *directory* node, kept for child-path
        // construction. Files never need their path stored.
        let mut dir_paths: Vec<Option<String>> = vec![None; n];

        for i in 0..n {
            let node = &scan.nodes[i];
            let path = match node.parent {
                None => normalize(&scan.root_path),
                Some(p) => {
                    let parent_path = dir_paths[p as usize]
                        .as_deref()
                        .expect("parent is a directory seen earlier in DFS order");
                    format!("{parent_path}/{}", node.name)
                }
            };

            matches[i] = match engine.best_match(&path) {
                Some(m) => Some(MatchInfo {
                    compiled_idx: m.compiled_idx,
                    inherited: false,
                }),
                None => node.parent.and_then(|p| {
                    matches[p as usize].map(|pm| MatchInfo {
                        compiled_idx: pm.compiled_idx,
                        inherited: true,
                    })
                }),
            };

            if node.is_dir {
                dir_paths[i] = Some(path);
            }
        }

        ClassifiedScan { matches }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::parser::parse_profiles;
    use crate::scanner::types::{FileNode, ScanResult};

    fn node(name: &str, parent: Option<u32>, is_dir: bool, size: u64) -> FileNode {
        FileNode {
            name: name.into(),
            parent,
            size,
            is_dir,
            file_count: if is_dir { 0 } else { 1 },
            child_count: 0,
            modified: 0,
            accessed: 0,
            created: 0,
            attributes: 0,
            is_symlink: false,
        }
    }

    #[test]
    fn classifies_and_inherits() {
        std::env::set_var("DS_TEST_ROOT", "C:/data");
        let yaml = r#"
app: { name: "TestApp", id: "test-app" }
paths:
  - pattern: '%DS_TEST_ROOT%/app/cache/**'
    classification: safe
    category: cache
    description: "cache"
    confidence: verified
"#;
        let engine =
            ProfileEngine::compile(parse_profiles(&[("t".into(), yaml.into())]).unwrap()).unwrap();

        // C:/data -> app -> cache -> blob.bin ; plus unrelated.txt
        let scan = ScanResult {
            root_path: r"C:\data".into(),
            nodes: vec![
                node(r"C:\data", None, true, 0),
                node("app", Some(0), true, 0),
                node("cache", Some(1), true, 0),
                node("blob.bin", Some(2), false, 10),
                node("unrelated.txt", Some(0), false, 5),
            ],
            issues: vec![],
            duration_ms: 0,
        };

        let classified = Classifier::classify(&engine, &scan);
        // cache dir matches via base pattern
        assert_eq!(classified.classification(&engine, 2), Classification::Safe);
        // file inside matches via `**`
        assert_eq!(classified.classification(&engine, 3), Classification::Safe);
        assert!(!classified.is_unknown(3));
        // unknown file defaults to keep
        assert_eq!(classified.classification(&engine, 4), Classification::Keep);
        assert!(classified.is_unknown(4));
    }
}
