//! App installation detection: is a profiled app actually present on this
//! machine? Used by the UI to sort/badge apps and to flag orphaned data.

use std::collections::HashSet;

use super::parser::expand_env;
use super::Profile;

#[derive(Debug, Clone, serde::Serialize)]
pub struct DetectionResult {
    pub app_id: String,
    pub installed: bool,
    /// What triggered the positive detection, for display ("found at ...").
    pub evidence: Option<String>,
}

/// Detect via install paths and registry keys only. Prefer
/// [`detect_with_processes`] when a process snapshot is available; it also
/// catches apps installed to custom locations.
pub fn detect(profile: &Profile) -> DetectionResult {
    detect_with_processes(profile, None)
}

/// Detect via paths, registry keys, and (when a snapshot is provided)
/// running processes. `running` holds lowercase executable names.
pub fn detect_with_processes(
    profile: &Profile,
    running: Option<&HashSet<String>>,
) -> DetectionResult {
    for raw in &profile.detection.paths {
        if let Some(expanded) = expand_env(raw) {
            let path = expanded.replace('/', std::path::MAIN_SEPARATOR_STR);
            if std::path::Path::new(&path).exists() {
                return DetectionResult {
                    app_id: profile.app.id.clone(),
                    installed: true,
                    evidence: Some(format!("found {path}")),
                };
            }
        }
    }

    #[cfg(windows)]
    for key in &profile.detection.registry_keys {
        if registry_key_exists(key) {
            return DetectionResult {
                app_id: profile.app.id.clone(),
                installed: true,
                evidence: Some(format!("registry key {key}")),
            };
        }
    }

    if let Some(running) = running {
        for name in &profile.detection.processes {
            if running.contains(&name.to_ascii_lowercase()) {
                return DetectionResult {
                    app_id: profile.app.id.clone(),
                    installed: true,
                    evidence: Some(format!("process {name} is running")),
                };
            }
        }
    }

    DetectionResult {
        app_id: profile.app.id.clone(),
        installed: false,
        evidence: None,
    }
}

pub fn detect_all(profiles: &[Profile]) -> Vec<DetectionResult> {
    profiles.iter().map(detect).collect()
}

pub fn detect_all_with_processes(
    profiles: &[Profile],
    running: Option<&HashSet<String>>,
) -> Vec<DetectionResult> {
    profiles
        .iter()
        .map(|p| detect_with_processes(p, running))
        .collect()
}

#[cfg(windows)]
fn registry_key_exists(key: &str) -> bool {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;

    let (hive, rest) = match key.split_once('\\') {
        Some((h, r)) => (h, r),
        None => return false,
    };
    let hive = match hive.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => RegKey::predef(HKEY_LOCAL_MACHINE),
        "HKCU" | "HKEY_CURRENT_USER" => RegKey::predef(HKEY_CURRENT_USER),
        _ => return false,
    };
    hive.open_subkey_with_flags(rest, KEY_READ).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::parser::parse_profiles;

    #[test]
    fn a_running_process_counts_as_installed() {
        let yaml = r#"
app: { name: "Ghost", id: "ghost" }
detection:
  paths: ['Z:/definitely/not/installed/here']
  processes: ["Ghost.exe"]
paths:
  - pattern: 'Z:/x/**'
    classification: keep
    category: data
    description: "x"
    confidence: verified
"#;
        let profiles = parse_profiles(&[("g".into(), yaml.into())]).unwrap();

        let none: HashSet<String> = HashSet::new();
        assert!(!detect_with_processes(&profiles[0], Some(&none)).installed);

        let running: HashSet<String> = ["ghost.exe".to_string()].into();
        let hit = detect_with_processes(&profiles[0], Some(&running));
        assert!(hit.installed);
        assert!(hit.evidence.unwrap().contains("process"));
    }
}
