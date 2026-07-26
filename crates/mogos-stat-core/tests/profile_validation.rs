//! Validates the shipped profile database in profiles/.
//!
//! This is the test behind the profile-validation CI job: every profile must
//! parse, compile, and meet the documentation bar defined in docs/SAFETY.md.

use mogos_stat_core::profiles::{parser, Classification, ProfileEngine};

fn profiles_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../profiles"))
}

#[test]
fn all_profiles_parse_and_compile() {
    let profiles = parser::load_profiles_dir(profiles_dir()).expect("profiles must parse");
    assert!(
        profiles.len() >= 10,
        "expected at least 10 resolved profiles, got {}",
        profiles.len()
    );
    ProfileEngine::compile(profiles).expect("all patterns must compile as globs");
}

#[test]
fn every_profile_has_rules_and_ids_are_kebab_case() {
    let profiles = parser::load_profiles_dir(profiles_dir()).unwrap();
    for p in &profiles {
        assert!(
            !p.paths.is_empty(),
            "profile '{}' has no path rules",
            p.app.id
        );
        assert!(
            p.app
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "profile id '{}' is not kebab-case",
            p.app.id
        );
    }
}

/// Safety bar: a rule may only claim `safe` if it tells the user what
/// happens on deletion and how the data comes back.
#[test]
fn safe_rules_document_consequences_and_regeneration() {
    let profiles = parser::load_profiles_dir(profiles_dir()).unwrap();
    for p in &profiles {
        for rule in &p.paths {
            if rule.classification == Classification::Safe {
                assert!(
                    rule.consequences.as_deref().is_some_and(|s| !s.is_empty()),
                    "safe rule '{}' in '{}' is missing consequences",
                    rule.pattern,
                    p.app.id
                );
                assert!(
                    rule.regeneration.as_deref().is_some_and(|s| !s.is_empty()),
                    "safe rule '{}' in '{}' is missing regeneration",
                    rule.pattern,
                    p.app.id
                );
            }
            assert!(
                !rule.description.trim().is_empty(),
                "rule '{}' in '{}' has an empty description",
                rule.pattern,
                p.app.id
            );
        }
    }
}

/// Location-independent globs (starting `**/`) match anywhere on disk, so
/// they must declare a context condition (`requires_sibling` /
/// `requires_child`) unless the directory name is distinctive enough to be
/// unambiguous (dot-prefixed tool dirs, dunder names).
#[test]
fn broad_wildcard_rules_declare_context_conditions() {
    let distinctive_prefixes = ["**/.git/", "**/__pycache__"];
    let profiles = parser::load_profiles_dir(profiles_dir()).unwrap();
    for p in &profiles {
        for rule in &p.paths {
            if !rule.pattern.starts_with("**/") {
                continue;
            }
            let distinctive = distinctive_prefixes
                .iter()
                .any(|d| rule.pattern.starts_with(d) || rule.pattern == d.trim_end_matches('/'));
            assert!(
                rule.requires_sibling.is_some() || rule.requires_child.is_some() || distinctive,
                "broad rule '{}' in '{}' needs requires_sibling/requires_child \
                 (or add its distinctive name to this test's allowlist)",
                rule.pattern,
                p.app.id
            );
        }
    }
}

/// No profile rule may mark anything under the hard-forbidden system
/// locations as safe (docs/SAFETY.md hard rule 1).
#[test]
fn no_safe_rule_touches_forbidden_locations() {
    let forbidden = [
        "windows/system32",
        "windows/winsxs",
        "windows/boot",
        "system volume information",
    ];
    let profiles = parser::load_profiles_dir(profiles_dir()).unwrap();
    for p in &profiles {
        for rule in &p.paths {
            if rule.classification == Classification::Safe {
                let pattern = rule.pattern.to_ascii_lowercase();
                for f in &forbidden {
                    assert!(
                        !pattern.contains(f),
                        "safe rule '{}' in '{}' targets forbidden location '{}'",
                        rule.pattern,
                        p.app.id,
                        f
                    );
                }
            }
        }
    }
}
