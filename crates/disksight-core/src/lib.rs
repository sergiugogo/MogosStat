//! disksight-core, the engine behind DiskSight.
//!
//! Contains the filesystem scanner, the app-profile database (parsing,
//! matching, app detection) and the classifier that turns a raw scan into
//! risk-annotated recommendations. This crate has no GUI dependencies so it
//! can be exercised from the CLI and from tests.

pub mod analyzer;
pub mod profiles;
pub mod scanner;

pub use analyzer::classifier::{ClassifiedScan, Classifier, MatchInfo};
pub use profiles::{Classification, Confidence, PathRule, Profile, ProfileEngine};
pub use scanner::types::{FileNode, ScanError, ScanProgress, ScanResult};
pub use scanner::walker::{scan, ScanOptions};
