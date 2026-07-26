pub mod detector;
pub mod matcher;
pub mod parser;
pub mod update;

use serde::{Deserialize, Serialize};

/// Risk tier for a matched path. Ordering matters: when several rules match
/// the same path with equal specificity, the safest (highest) tier wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Classification {
    Safe,
    Caution,
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Verified,
    Community,
    Inferred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleCategory {
    Cache,
    Temp,
    Build,
    Log,
    Config,
    Data,
    Media,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppMeta {
    pub name: String,
    pub id: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Template profiles only exist to be inherited from; they are never
    /// matched or shown directly.
    #[serde(default)]
    pub template: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Detection {
    #[serde(default)]
    pub registry_keys: Vec<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub processes: Vec<String>,
}

/// One classified path pattern inside a profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathRule {
    /// Glob pattern, `/`-separated, supporting `%ENV%` variables and, in
    /// templates, `${VAR}` placeholders filled in by inheritors.
    pub pattern: String,
    /// The rule only applies when the matched node's PARENT directory
    /// contains an entry with this name (simple `*`/`?` globs allowed).
    /// Makes broad patterns context-aware: `**/node_modules` with
    /// `requires_sibling: package.json` only fires next to a real project,
    /// never inside an installed app's internals.
    #[serde(default)]
    pub requires_sibling: Option<String>,
    /// The rule only applies when the matched directory itself contains an
    /// entry with this name, e.g. `**/.venv` with `requires_child:
    /// pyvenv.cfg`.
    #[serde(default)]
    pub requires_child: Option<String>,
    pub classification: Classification,
    pub category: RuleCategory,
    pub description: String,
    #[serde(default)]
    pub consequences: Option<String>,
    #[serde(default)]
    pub regeneration: Option<String>,
    #[serde(default)]
    pub typical_size: Option<String>,
    pub confidence: Confidence,
    #[serde(default)]
    pub source: Option<String>,
}

/// `inherits` entry: pull every rule from a template profile, substituting
/// `${VAR}` placeholders with the given values.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inherit {
    pub from: String,
    #[serde(default)]
    pub vars: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub app: AppMeta,
    #[serde(default)]
    pub detection: Detection,
    #[serde(default)]
    pub inherits: Vec<Inherit>,
    #[serde(default)]
    pub paths: Vec<PathRule>,
}

pub use matcher::{CompiledRule, ProfileEngine, RuleMatch};
