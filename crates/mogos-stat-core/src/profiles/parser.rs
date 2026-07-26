//! Loading and resolving app profiles.
//!
//! Profiles are YAML files (one per app). A profile may inherit rules from a
//! *template* profile (e.g. `chromium-base`) by substituting `${VAR}`
//! placeholders in the template's patterns, this keeps the dozens of
//! Chromium-based browsers down to a few lines each.

use std::collections::BTreeMap;
use std::path::Path;

use super::{PathRule, Profile};

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("failed to read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("failed to parse {path}: {source}")]
    Parse {
        path: String,
        source: serde_yaml_ng::Error,
    },
    #[error("profile '{0}' inherits from unknown template '{1}'")]
    UnknownTemplate(String, String),
    #[error("duplicate profile id '{0}'")]
    DuplicateId(String),
}

/// Parse a set of (name, yaml) pairs and resolve inheritance.
/// Template profiles are consumed during resolution and not returned.
pub fn parse_profiles(sources: &[(String, String)]) -> Result<Vec<Profile>, ProfileError> {
    let mut all: Vec<Profile> = Vec::new();
    for (name, yaml) in sources {
        let profile: Profile = serde_yaml_ng::from_str(yaml).map_err(|e| ProfileError::Parse {
            path: name.clone(),
            source: e,
        })?;
        all.push(profile);
    }

    let mut seen = std::collections::HashSet::new();
    for p in &all {
        if !seen.insert(p.app.id.clone()) {
            return Err(ProfileError::DuplicateId(p.app.id.clone()));
        }
    }

    let templates: BTreeMap<String, Profile> = all
        .iter()
        .filter(|p| p.app.template)
        .map(|p| (p.app.id.clone(), p.clone()))
        .collect();

    let mut resolved = Vec::new();
    for mut profile in all.into_iter().filter(|p| !p.app.template) {
        let inherits = std::mem::take(&mut profile.inherits);
        for inherit in inherits {
            let template = templates.get(&inherit.from).ok_or_else(|| {
                ProfileError::UnknownTemplate(profile.app.id.clone(), inherit.from.clone())
            })?;
            for rule in &template.paths {
                profile.paths.push(substitute_vars(rule, &inherit.vars));
            }
        }
        resolved.push(profile);
    }
    Ok(resolved)
}

/// Load every `*.yaml` / `*.yml` file in a directory.
pub fn load_profiles_dir<P: AsRef<Path>>(dir: P) -> Result<Vec<Profile>, ProfileError> {
    let dir = dir.as_ref();
    let mut sources = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| ProfileError::Read {
        path: dir.display().to_string(),
        source: e,
    })?;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_yaml = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
            .unwrap_or(false);
        if !is_yaml {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| ProfileError::Read {
            path: path.display().to_string(),
            source: e,
        })?;
        sources.push((path.display().to_string(), text));
    }
    parse_profiles(&sources)
}

/// Cheap app-id extraction, used to layer override profiles over embedded
/// ones without resolving the whole set twice.
pub fn peek_app_id(yaml: &str) -> Option<String> {
    serde_yaml_ng::from_str::<Profile>(yaml)
        .ok()
        .map(|p| p.app.id)
}

/// Layer override sources over a base set: an override whose app id matches
/// a base profile replaces it, new ids are appended. Sources that fail to
/// parse stay untouched here; `parse_profiles` reports them properly later.
pub fn layer_sources(
    base: &[(String, String)],
    overrides: &[(String, String)],
) -> Vec<(String, String)> {
    let override_ids: std::collections::HashSet<String> = overrides
        .iter()
        .filter_map(|(_, text)| peek_app_id(text))
        .collect();
    let mut out: Vec<(String, String)> = base
        .iter()
        .filter(|(_, text)| {
            peek_app_id(text)
                .map(|id| !override_ids.contains(&id))
                .unwrap_or(true)
        })
        .cloned()
        .collect();
    out.extend(overrides.iter().cloned());
    out
}

fn substitute_vars(rule: &PathRule, vars: &BTreeMap<String, String>) -> PathRule {
    let mut out = rule.clone();
    for (key, value) in vars {
        let needle = format!("${{{key}}}");
        out.pattern = out.pattern.replace(&needle, value);
        out.description = out.description.replace(&needle, value);
    }
    out
}

/// Expand `%VAR%` environment references (case-insensitive, Windows style).
/// Unknown variables leave the pattern unexpandable, the caller skips such
/// rules on this machine rather than matching a literal `%VAR%` path.
pub fn expand_env(pattern: &str) -> Option<String> {
    expand_env_inner(pattern, false)
}

/// Like [`expand_env`] but glob-escapes each substituted value, for use when
/// the result is compiled as a glob pattern. Without this, a real path
/// containing `[`, `]`, `{`, `}`, `*` or `?` (e.g. a user directory named
/// `Data [backup]`) would corrupt the pattern or abort compilation entirely.
pub fn expand_env_glob(pattern: &str) -> Option<String> {
    expand_env_inner(pattern, true)
}

fn expand_env_inner(pattern: &str, glob_escape: bool) -> Option<String> {
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            // Unpaired '%', treat literally.
            out.push('%');
            rest = after;
            continue;
        };
        let var_name = &after[..end];
        let value = lookup_env(var_name)?;
        if glob_escape {
            out.push_str(&globset::escape(&value));
        } else {
            out.push_str(&value);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn lookup_env(name: &str) -> Option<String> {
    // Environment lookup on Windows is case-insensitive; emulate that here so
    // profiles behave the same on all platforms (useful for tests on CI).
    if let Ok(v) = std::env::var(name) {
        return Some(v);
    }
    let upper = name.to_ascii_uppercase();
    std::env::vars()
        .find(|(k, _)| k.to_ascii_uppercase() == upper)
        .map(|(_, v)| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = r#"
app: { name: "Chromium Base", id: "chromium-base", template: true }
paths:
  - pattern: '${DATA}/*/Cache/**'
    classification: safe
    category: cache
    description: "HTTP cache for ${DATA}."
    confidence: verified
"#;

    const CHILD: &str = r#"
app: { name: "Google Chrome", id: "google-chrome" }
inherits:
  - from: chromium-base
    vars: { DATA: '%LOCALAPPDATA%/Google/Chrome/User Data' }
paths:
  - pattern: '%LOCALAPPDATA%/Google/Chrome/User Data/*/Bookmarks'
    classification: keep
    category: data
    description: "Saved bookmarks."
    confidence: verified
"#;

    #[test]
    fn inheritance_substitutes_vars() {
        let profiles =
            parse_profiles(&[("t".into(), TEMPLATE.into()), ("c".into(), CHILD.into())]).unwrap();
        assert_eq!(profiles.len(), 1); // template consumed
        let chrome = &profiles[0];
        assert_eq!(chrome.paths.len(), 2);
        assert_eq!(
            chrome.paths[1].pattern,
            "%LOCALAPPDATA%/Google/Chrome/User Data/*/Cache/**"
        );
    }

    #[test]
    fn env_expansion_is_case_insensitive_and_fails_closed() {
        std::env::set_var("MOGOSTAT_TEST_VAR", "C:/Users/test");
        assert_eq!(
            expand_env("%mogostat_test_var%/x").as_deref(),
            Some("C:/Users/test/x")
        );
        assert_eq!(expand_env("%DOES_NOT_EXIST_12345%/x"), None);
    }
}
