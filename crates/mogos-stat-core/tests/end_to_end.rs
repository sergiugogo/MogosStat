//! End-to-end engine test: build a real directory tree on disk, scan it,
//! classify it against a synthetic profile, and check the reports.

use std::fs;
use std::path::Path;

use mogos_stat_core::analyzer::reports;
use mogos_stat_core::profiles::{parser, Classification, ProfileEngine};
use mogos_stat_core::{scan, Classifier, ScanOptions};

/// The form a profile pattern has to be anchored at for it to match.
///
/// The scanner canonicalizes its root before walking, so classification sees
/// fully resolved long paths. Anchoring a pattern at whatever string the
/// temp-directory API happened to hand back is therefore not enough: if the two
/// disagree, every rule silently misses and the tree reads as unknown.
///
/// They disagree on GitHub's Windows runners, where `TEMP` arrives as an 8.3
/// short path (`C:\Users\RUNNER~1\AppData\Local\Temp`) because the account name
/// exceeds eight characters. A short local username hides the problem, which is
/// how this passed locally and failed in CI.
fn anchor(dir: &Path) -> String {
    let canonical = dir
        .canonicalize()
        .expect("the temp directory must canonicalize");
    let text = canonical.to_string_lossy().to_string();
    // canonicalize returns a verbatim path; the scanner strips that prefix for
    // display, and patterns are matched against the stripped form.
    let verbatim: String = ['\\', '\\', '?', '\\'].iter().collect();
    text.strip_prefix(&verbatim).unwrap_or(&text).to_string()
}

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
    std::env::set_var("MOGOSTAT_E2E_ROOT", anchor(root));
    let yaml = r#"
app: { name: "E2E App", id: "e2e-app" }
paths:
  - pattern: '%MOGOSTAT_E2E_ROOT%/app/cache/**'
    classification: safe
    category: cache
    description: "Test cache."
    consequences: "None."
    regeneration: "Automatic."
    confidence: verified
  - pattern: '%MOGOSTAT_E2E_ROOT%/app/settings.json'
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

    // query_files filters over the whole arena.
    let base_query = reports::FileQuery {
        path_contains: None,
        risk: reports::RiskFilter::All,
        min_size: 0,
        min_age_days: 0,
        age_from_modified: false,
        limit: 500,
    };

    let safe_only = reports::query_files(
        &engine,
        &result,
        &classified,
        &reports::FileQuery {
            risk: reports::RiskFilter::Safe,
            ..base_query.clone()
        },
    );
    assert_eq!(safe_only.len(), 2);
    assert!(safe_only.iter().all(|f| f.path.contains("cache")));

    let unknown_only = reports::query_files(
        &engine,
        &result,
        &classified,
        &reports::FileQuery {
            risk: reports::RiskFilter::Unknown,
            ..base_query.clone()
        },
    );
    assert_eq!(unknown_only.len(), 1);
    assert!(unknown_only[0].path.ends_with("report.txt"));

    let by_size = reports::query_files(
        &engine,
        &result,
        &classified,
        &reports::FileQuery {
            min_size: 3000,
            ..base_query.clone()
        },
    );
    assert_eq!(by_size.len(), 2); // 4096 and 3072 byte files

    // Files were just created, so a 30-day age floor excludes everything.
    let old_only = reports::query_files(
        &engine,
        &result,
        &classified,
        &reports::FileQuery {
            min_age_days: 30,
            ..base_query.clone()
        },
    );
    assert!(old_only.is_empty());

    let by_name = reports::query_files(
        &engine,
        &result,
        &classified,
        &reports::FileQuery {
            path_contains: Some("REPORT".into()),
            ..base_query
        },
    );
    assert_eq!(by_name.len(), 1, "path matching is case-insensitive");
}

/// Conditional rules: `requires_sibling` must anchor broad build-artifact
/// globs to real projects and leave look-alike folders unclassified.
#[test]
fn requires_sibling_distinguishes_projects_from_lookalikes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // A real project: node_modules next to package.json.
    fs::create_dir_all(root.join("project/node_modules/lodash")).unwrap();
    fs::write(root.join("project/package.json"), b"{}").unwrap();
    fs::write(
        root.join("project/node_modules/lodash/index.js"),
        vec![0u8; 100],
    )
    .unwrap();

    // A look-alike: an installed app shipping its own node_modules,
    // with no package.json next to it.
    fs::create_dir_all(root.join("installed-app/node_modules/dep")).unwrap();
    fs::write(
        root.join("installed-app/node_modules/dep/index.js"),
        vec![0u8; 100],
    )
    .unwrap();

    std::env::set_var("MOGOSTAT_COND_ROOT", anchor(root));
    let yaml = r#"
app: { name: "Node", id: "node-test" }
paths:
  - pattern: '%MOGOSTAT_COND_ROOT%/**/node_modules'
    requires_sibling: 'package.json'
    classification: caution
    category: build
    description: "project deps"
    confidence: verified
"#;
    let engine =
        ProfileEngine::compile(parser::parse_profiles(&[("n".into(), yaml.into())]).unwrap())
            .unwrap();

    let result = scan(root, &ScanOptions::default(), |_| {}).unwrap();
    let classified = Classifier::classify(&engine, &result);

    let find = |suffix: &str| -> u32 {
        (0..result.nodes.len() as u32)
            .find(|&i| result.full_path(i).ends_with(suffix))
            .unwrap_or_else(|| panic!("node ending with {suffix} not found"))
    };

    // The real project's node_modules is classified (dir + inherited file).
    let project_nm = find(&format!(
        "project{0}node_modules",
        std::path::MAIN_SEPARATOR
    ));
    assert!(!classified.is_unknown(project_nm));
    assert_eq!(
        classified.classification(&engine, project_nm),
        Classification::Caution
    );
    let project_file = find(&format!("lodash{0}index.js", std::path::MAIN_SEPARATOR));
    assert!(!classified.is_unknown(project_file));

    // The look-alike stays unknown (kept): the condition failed.
    let app_nm = find(&format!(
        "installed-app{0}node_modules",
        std::path::MAIN_SEPARATOR
    ));
    assert!(classified.is_unknown(app_nm));
    let app_file = find(&format!("dep{0}index.js", std::path::MAIN_SEPARATOR));
    assert!(classified.is_unknown(app_file));
}
