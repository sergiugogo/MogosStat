#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;

use disksight_core::profiles::{parser, ProfileEngine};
use include_dir::{include_dir, Dir};

/// App profiles are embedded at compile time so the binary is self-contained;
/// the community profile repo can later be layered on top via the updater.
static PROFILES: Dir = include_dir!("$CARGO_MANIFEST_DIR/../profiles");

fn load_engine() -> ProfileEngine {
    let sources: Vec<(String, String)> = PROFILES
        .files()
        .filter(|f| {
            f.path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
                .unwrap_or(false)
        })
        .filter_map(|f| {
            f.contents_utf8()
                .map(|s| (f.path().display().to_string(), s.to_string()))
        })
        .collect();
    let profiles = parser::parse_profiles(&sources).expect("bundled profiles must parse");
    ProfileEngine::compile(profiles).expect("bundled profiles must compile")
}

fn open_db() -> Option<disksight_core::db::Db> {
    let dir = std::env::var("LOCALAPPDATA").ok()?;
    let path = std::path::PathBuf::from(dir)
        .join("DiskSight")
        .join("disksight.db");
    match disksight_core::db::Db::open(&path) {
        Ok(db) => Some(db),
        Err(e) => {
            eprintln!("scan history unavailable: {e}");
            None
        }
    }
}

fn main() {
    let engine = load_engine();
    tauri::Builder::default()
        .manage(state::AppState::new(engine, open_db()))
        .invoke_handler(tauri::generate_handler![
            commands::list_drives,
            commands::start_scan,
            commands::get_treemap,
            commands::get_node_details,
            commands::get_recommendations,
            commands::query_files,
            commands::get_scan_history,
            commands::clean_nodes,
            commands::get_quarantine,
            commands::restore_quarantine,
            commands::purge_quarantine,
            commands::purge_expired_quarantine,
            commands::set_grace_days,
            commands::find_duplicates,
            commands::get_setting_value,
            commands::set_setting_value,
            commands::access_times_reliable,
            commands::get_apps,
            commands::export_csv,
            commands::open_in_explorer,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DiskSight");
}
