//! App installation detection: is a profiled app actually present on this
//! machine? Used by the UI to sort/badge apps and to flag orphaned data.

use super::parser::expand_env;
use super::Profile;

#[derive(Debug, Clone, serde::Serialize)]
pub struct DetectionResult {
    pub app_id: String,
    pub installed: bool,
    /// What triggered the positive detection, for display ("found at ...").
    pub evidence: Option<String>,
}

pub fn detect(profile: &Profile) -> DetectionResult {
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

    DetectionResult {
        app_id: profile.app.id.clone(),
        installed: false,
        evidence: None,
    }
}

pub fn detect_all(profiles: &[Profile]) -> Vec<DetectionResult> {
    profiles.iter().map(detect).collect()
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
