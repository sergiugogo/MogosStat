//! Compiles profile path rules into a single `GlobSet` and answers
//! "which rule owns this path?" queries.

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use super::parser::expand_env_glob;
use super::Profile;

/// A rule after env expansion, tied back to its profile.
#[derive(Debug, Clone)]
pub struct CompiledRule {
    pub profile_idx: u32,
    /// Index into `Profile::paths` of the owning profile.
    pub rule_idx: u32,
    /// Fully expanded, `/`-normalized pattern (for specificity ranking).
    pub expanded: String,
}

#[derive(Debug, Clone, Copy)]
pub struct RuleMatch {
    /// Index into `ProfileEngine::rules`.
    pub compiled_idx: u32,
}

pub struct ProfileEngine {
    pub profiles: Vec<Profile>,
    pub rules: Vec<CompiledRule>,
    glob_set: GlobSet,
    /// glob index -> rules index (a rule may compile to two globs: the
    /// pattern itself plus its base directory for `.../**` patterns).
    glob_to_rule: Vec<u32>,
    /// Rules whose pattern references an env var that doesn't exist on this
    /// machine; reported so profile authors can notice typos.
    pub skipped_patterns: Vec<String>,
}

impl ProfileEngine {
    pub fn compile(profiles: Vec<Profile>) -> Result<Self, globset::Error> {
        let mut builder = GlobSetBuilder::new();
        let mut rules = Vec::new();
        let mut glob_to_rule = Vec::new();
        let mut skipped = Vec::new();

        for (p_idx, profile) in profiles.iter().enumerate() {
            for (r_idx, rule) in profile.paths.iter().enumerate() {
                let Some(expanded) = expand_env_glob(&rule.pattern) else {
                    skipped.push(rule.pattern.clone());
                    continue;
                };
                // Env values ending in a separator (JAVA_HOME=C:\jdk\) would
                // otherwise leave a "//" that literal-separator globs can
                // never match, silently killing the rule.
                let expanded = collapse_slashes(&normalize(&expanded));
                let compiled_idx = rules.len() as u32;

                let mut add = |pattern: &str| -> Result<(), globset::Error> {
                    let glob = GlobBuilder::new(pattern)
                        .literal_separator(true)
                        .case_insensitive(true)
                        .build()?;
                    builder.add(glob);
                    glob_to_rule.push(compiled_idx);
                    Ok(())
                };

                add(&expanded)?;
                // `foo/**` matches everything *inside* foo but not foo
                // itself; add the base dir so the directory node also gets
                // classified (and the treemap can color the whole block).
                if let Some(base) = expanded.strip_suffix("/**") {
                    add(base)?;
                }

                rules.push(CompiledRule {
                    profile_idx: p_idx as u32,
                    rule_idx: r_idx as u32,
                    expanded,
                });
            }
        }

        Ok(Self {
            profiles,
            rules,
            glob_set: builder.build()?,
            glob_to_rule,
            skipped_patterns: skipped,
        })
    }

    /// All rules matching a path, most-preferred first: the most specific
    /// (longest expanded pattern) wins; on a tie the safest classification
    /// wins (Keep > Caution > Safe) per the safety principles. Callers walk
    /// this list to apply per-rule conditions (`requires_sibling` etc.).
    pub fn candidates(&self, normalized_path: &str) -> Vec<u32> {
        let globs = self.glob_set.matches(normalized_path);
        let mut rule_indices: Vec<u32> = globs.into_iter().map(|g| self.glob_to_rule[g]).collect();
        rule_indices.sort_unstable();
        rule_indices.dedup();
        rule_indices.sort_by_key(|&idx| {
            let rule = &self.rules[idx as usize];
            let class = self.rule(idx).classification;
            std::cmp::Reverse((rule.expanded.len(), class))
        });
        rule_indices
    }

    /// The single best unconditional match; see [`Self::candidates`].
    pub fn best_match(&self, normalized_path: &str) -> Option<RuleMatch> {
        self.candidates(normalized_path)
            .first()
            .map(|&compiled_idx| RuleMatch { compiled_idx })
    }

    pub fn rule(&self, compiled_idx: u32) -> &super::PathRule {
        let c = &self.rules[compiled_idx as usize];
        &self.profiles[c.profile_idx as usize].paths[c.rule_idx as usize]
    }

    pub fn profile_of(&self, compiled_idx: u32) -> &Profile {
        let c = &self.rules[compiled_idx as usize];
        &self.profiles[c.profile_idx as usize]
    }
}

/// Collapse doubled separators (except a leading `//` for UNC paths).
fn collapse_slashes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_slash = false;
    for (i, c) in s.chars().enumerate() {
        if c == '/' && prev_slash && i > 1 {
            continue;
        }
        prev_slash = c == '/';
        out.push(c);
    }
    out
}

/// Normalize a filesystem path for matching: forward slashes, no verbatim
/// prefix, no trailing slash. Matching itself is case-insensitive via the
/// glob flags, so case is preserved here.
pub fn normalize(path: &str) -> String {
    let s = path.strip_prefix(r"\\?\").unwrap_or(path);
    let mut out = s.replace('\\', "/");
    while out.ends_with('/') && out.len() > 3 {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::parser::parse_profiles;
    use super::super::Classification;
    use super::*;

    fn engine() -> ProfileEngine {
        std::env::set_var("DISKSIGHT_TEST_LAD", r"C:\Users\test\AppData\Local");
        let yaml = r#"
app: { name: "Google Chrome", id: "google-chrome" }
paths:
  - pattern: '%DISKSIGHT_TEST_LAD%/Google/Chrome/User Data/*/Cache/**'
    classification: safe
    category: cache
    description: "HTTP cache."
    confidence: verified
  - pattern: '%DISKSIGHT_TEST_LAD%/Google/Chrome/User Data/*/Bookmarks'
    classification: keep
    category: data
    description: "Bookmarks."
    confidence: verified
  - pattern: '%DISKSIGHT_TEST_LAD%/Google/Chrome/**'
    classification: caution
    category: data
    description: "Other Chrome data."
    confidence: community
"#;
        let profiles = parse_profiles(&[("chrome".into(), yaml.into())]).unwrap();
        ProfileEngine::compile(profiles).unwrap()
    }

    #[test]
    fn matches_files_inside_cache_case_insensitively() {
        let e = engine();
        let m = e
            .best_match(&normalize(
                r"c:\users\TEST\appdata\local\google\chrome\user data\Default\Cache\f_000001",
            ))
            .expect("should match");
        assert_eq!(e.rule(m.compiled_idx).classification, Classification::Safe);
    }

    #[test]
    fn matches_the_cache_directory_itself() {
        let e = engine();
        let m = e
            .best_match(&normalize(
                r"C:\Users\test\AppData\Local\Google\Chrome\User Data\Default\Cache",
            ))
            .expect("base dir should match");
        assert_eq!(e.rule(m.compiled_idx).classification, Classification::Safe);
    }

    #[test]
    fn more_specific_rule_beats_catch_all() {
        let e = engine();
        let m = e
            .best_match(&normalize(
                r"C:\Users\test\AppData\Local\Google\Chrome\User Data\Default\Bookmarks",
            ))
            .unwrap();
        assert_eq!(e.rule(m.compiled_idx).classification, Classification::Keep);
    }

    #[test]
    fn unrelated_paths_do_not_match() {
        let e = engine();
        assert!(e
            .best_match(&normalize(r"C:\Users\test\Documents\notes.txt"))
            .is_none());
    }

    fn single_rule_engine(pattern: &str) -> ProfileEngine {
        let yaml = format!(
            r#"
app: {{ name: "T", id: "t" }}
paths:
  - pattern: '{pattern}'
    classification: safe
    category: cache
    description: "x"
    confidence: verified
"#
        );
        let profiles = parse_profiles(&[("t".into(), yaml)]).unwrap();
        ProfileEngine::compile(profiles).unwrap()
    }

    /// Env values containing glob metacharacters must neither abort engine
    /// compilation nor change match semantics.
    #[test]
    fn env_values_with_glob_metacharacters_are_escaped() {
        std::env::set_var("DS_TEST_BRACKETS", r"C:\Data [backup] {x}");
        let e = single_rule_engine("%DS_TEST_BRACKETS%/cache/**");
        assert!(e.skipped_patterns.is_empty());
        assert!(e
            .best_match(&normalize(r"C:\Data [backup] {x}\cache\f.bin"))
            .is_some());
        assert!(e.best_match(&normalize(r"C:\Data x\cache\f.bin")).is_none());
    }

    /// Env values ending in a separator must not silently kill the rule.
    #[test]
    fn trailing_separator_env_values_still_match() {
        std::env::set_var("DS_TEST_TRAIL", r"C:\jdk\");
        let e = single_rule_engine("%DS_TEST_TRAIL%/lib/**");
        assert!(e.best_match(&normalize(r"C:\jdk\lib\rt.jar")).is_some());
    }
}
