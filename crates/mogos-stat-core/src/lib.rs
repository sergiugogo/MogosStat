//! mogos-stat-core, the engine behind Mogo's Stat.
//!
//! Contains the filesystem scanner, the app-profile database (parsing,
//! matching, app detection) and the classifier that turns a raw scan into
//! risk-annotated recommendations. This crate has no GUI dependencies so it
//! can be exercised from the CLI and from tests.

pub mod analyzer;
pub mod cleaner;
pub mod db;
pub mod profiles;
pub mod scanner;

// Root re-exports are limited to what external consumers (CLI, Tauri shell)
// actually import; everything else lives at its module path only, so each
// type has exactly one canonical import.
pub use analyzer::classifier::{ClassifiedScan, Classifier};
pub use profiles::ProfileEngine;
pub use scanner::last_access_times_reliable;
pub use scanner::scan_auto;
pub use scanner::types::ScanResult;
pub use scanner::walker::{scan, ScanOptions};
