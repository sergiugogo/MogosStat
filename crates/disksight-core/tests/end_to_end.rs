//! End-to-end engine test: build a real directory tree on disk, scan it,
//! classify it against a synthetic profile, and check the reports.

use std::fs;

use disksight_core::analyzer::reports;
use disksight_core::profiles::{parser, Classification, ProfileEngine};
use disksight_core::{scan, Classifier, ScanOptions};

#[test]
fn scan_classify_and_report_a_real_tree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // Layout:
    //   app/cache/blob-a.bin   (4 KiB)  -> safe (matched by rule)
    //   app/cache/sub/b.bin    (2 KiB)  -> safe (inherited via **)
    //   app/settings.json      (1 KiB)  -> keep (matched by rule)
    //   documents/report.txt   (3 KiB)  -> unknown, kept by default
    fs::create_dir_all(root.join("app/cache/sub")).unwrap();
    fs::create_dir_all(root.join("documents")).unwrap();
    fs::write(root.join("app/cache/blob-a.bin"), vec![0u8; 4096]).unwrap();
    fs::write(root.join("app/cache/sub/b.bin"), vec![0u8; 2048]).unwrap();
    fs::write(root.join("app/settings.json"), vec![0u8; 1024]).unwrap();
    fs::write(root.join("documents/report.txt"), vec![0u8; 3072]).unwrap();

    // Profile anchored at the temp root via an env var, exactly how real
    // profiles anchor at %LOCALAPPDATA%.
    std::env::set_var("DISKSIGHT_E2E_ROOT", root.to_string_lossy().to_string());
    let yaml = r#"
app: { name: "E2E App", id: "e2e-app" }
paths:
  - pattern: '%DISKSIGHT_E2E_ROOT%/app/cache/**'
    classification: safe
    category: cache
    description: "Test cache."
    consequences: "None."
    regeneration: "Automatic."
    confidence: verified
  - pattern: '%DISKSIGHT_E2E_ROOT%/app/settings.json'
    classification: keep
    category: config
    description: "Test settings."
    confidence: verified
"#;
    let profiles = parser::parse_profiles(&[("e2e".into(), yaml.into())]).unwrap();
    let engine = ProfileEngine::compile(profiles).unwrap();

    let result = scan(root, &ScanOptions::default(), |_| {}).unwrap();
    let classified = Classifier::classify(&engine, &result);
    let summary = reports::summarize(&engine, &result, &classified);

    assert_eq!(summary.total_files, 4);
    assert_eq!(summary.total_size, 4096 + 2048 + 1024 + 3072);
    assert_eq!(summary.safe_size, 4096 + 2048, "both cache files are safe");
    assert_eq!(summary.keep_size, 1024, "settings.json is keep");
    assert_eq!(summary.unknown_size, 3072, "report.txt is unknown");
    assert_eq!(summary.caution_size, 0);

    // The recommendations should contain exactly one group (the cache rule;
    // keep-only groups exist too but safe comes first after sorting).
    let groups = reports::recommendation_groups(&engine, &result, &classified);
    let safe: Vec<_> = groups
        .iter()
        .filter(|g| g.classification == Classification::Safe)
        .collect();
    assert_eq!(safe.len(), 1);
    assert_eq!(safe[0].app_name, "E2E App");
    assert_eq!(safe[0].total_size, 4096 + 2048);
    assert_eq!(safe[0].file_count, 2);
    // The matched subtree root is the cache directory itself, exactly once.
    assert_eq!(safe[0].top_nodes.len(), 1);
    let top = safe[0].top_nodes[0];
    assert!(result.full_path(top).ends_with("cache"));

    // Largest files come back sorted and fully attributed.
    let top_files = reports::top_files(&engine, &result, &classified, 10);
    assert_eq!(top_files.len(), 4);
    assert!(top_files[0].size >= top_files[1].size);
    let blob = top_files
        .iter()
        .find(|f| f.path.ends_with("blob-a.bin"))
        .unwrap();
    assert_eq!(blob.classification, Classification::Safe);
    assert_eq!(blob.app_name.as_deref(), Some("E2E App"));
}
