//! The Phase 2 cleanup engine: quarantine-based "deletion".
//!
//! Nothing here ever deletes user data directly. "Cleaning" renames paths
//! into a per-volume quarantine folder and records them in the database;
//! permanent removal happens only through an explicit purge or after the
//! grace period expires (checked on app launch, never in the background).

pub mod forbidden;
pub mod quarantine;
pub mod secure_dir;
