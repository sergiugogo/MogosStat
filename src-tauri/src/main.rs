#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;

use include_dir::{include_dir, Dir};
use mogos_stat_core::profiles::{parser, ProfileEngine};
use tauri::Manager;

/// App profiles are embedded at compile time so the binary is self-contained;
/// updated profiles downloaded by the user are layered on top from
/// `%LOCALAPPDATA%\MogosStat\profiles` (same app id wins).
static PROFILES: Dir = include_dir!("$CARGO_MANIFEST_DIR/../profiles");

pub fn embedded_sources() -> Vec<(String, String)> {
    PROFILES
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
        .collect()
}

pub fn override_profiles_dir() -> Option<std::path::PathBuf> {
    std::env::var("LOCALAPPDATA").ok().map(|d| {
        std::path::PathBuf::from(d)
            .join("MogosStat")
            .join("profiles")
    })
}

fn override_sources() -> Vec<(String, String)> {
    let Some(dir) = override_profiles_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_yaml = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
            .unwrap_or(false);
        if is_yaml {
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((path.display().to_string(), text));
            }
        }
    }
    out
}

fn load_engine() -> ProfileEngine {
    let embedded = embedded_sources();
    let overrides = override_sources();
    if !overrides.is_empty() {
        let layered = parser::layer_sources(&embedded, &overrides);
        match parser::parse_profiles(&layered).map(ProfileEngine::compile) {
            Ok(Ok(engine)) => return engine,
            Ok(Err(e)) => eprintln!("updated profiles invalid ({e}); using the embedded set"),
            Err(e) => eprintln!("updated profiles invalid ({e}); using the embedded set"),
        }
    }
    // A broken user-updated profile must never brick the app: fall back to
    // the embedded set, which is validated in CI.
    let profiles = parser::parse_profiles(&embedded).expect("bundled profiles must parse");
    ProfileEngine::compile(profiles).expect("bundled profiles must compile")
}

fn open_db() -> Option<mogos_stat_core::db::Db> {
    let dir = std::env::var("LOCALAPPDATA").ok()?;
    let path = std::path::PathBuf::from(dir)
        .join("MogosStat")
        .join("mogostat.db");
    match mogos_stat_core::db::Db::open(&path) {
        Ok(db) => Some(db),
        Err(e) => {
            eprintln!("scan history unavailable: {e}");
            None
        }
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::TrayIconBuilder;

    let open = MenuItem::with_id(app, "open", "Open Mogo's Stat", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Mogo's Stat", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    TrayIconBuilder::with_id("mogostat-tray")
        .icon(app.default_window_icon().expect("window icon").clone())
        .tooltip("Mogo's Stat")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

fn setting_of(state: &state::AppState, key: &str) -> Option<String> {
    state
        .db
        .as_ref()
        .and_then(|db| db.lock().unwrap().get_setting(key).ok().flatten())
}

/// Periodic free-space check. Read-only: it only ever notifies; per the
/// safety rules there is no background cleanup of any kind.
fn spawn_space_monitor(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        use tauri_plugin_notification::NotificationExt;
        let mut alerted: std::collections::HashSet<String> = std::collections::HashSet::new();
        // First check shortly after launch, then every 15 minutes.
        let mut delay = std::time::Duration::from_secs(60);
        loop {
            tokio::time::sleep(delay).await;
            delay = std::time::Duration::from_secs(15 * 60);

            let threshold_gb: u64 =
                setting_of(&app.state::<state::AppState>(), "low_space_threshold_gb")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            if threshold_gb == 0 {
                continue;
            }
            let threshold = threshold_gb * 1024 * 1024 * 1024;
            let disks = sysinfo::Disks::new_with_refreshed_list();
            for disk in disks.iter() {
                let mount = disk.mount_point().display().to_string();
                if disk.available_space() < threshold {
                    // Alert once per drop below the threshold, not every tick.
                    if alerted.insert(mount.clone()) {
                        let _ = app
                            .notification()
                            .builder()
                            .title("Mogo's Stat: low disk space")
                            .body(format!(
                                "{mount} is down to {} free (alert threshold {threshold_gb} GB). \
                                 Open Mogo's Stat to find what to clean.",
                                commands::human_bytes(disk.available_space()),
                            ))
                            .show();
                    }
                } else {
                    alerted.remove(&mount);
                }
            }
        }
    });
}

fn main() {
    let engine = load_engine();
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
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
            commands::export_json,
            commands::export_html,
            commands::update_profiles,
            commands::profile_updates_available,
            commands::get_apps,
            commands::export_csv,
            commands::access_times_reliable,
            commands::open_in_explorer,
        ])
        .setup(|app| {
            build_tray(app)?;
            spawn_space_monitor(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Close-to-tray only when the user opted into background
                // monitoring; otherwise closing quits like a normal app.
                let tray_monitor = setting_of(&window.state::<state::AppState>(), "tray_monitor")
                    .map(|v| v == "1")
                    .unwrap_or(false);
                if tray_monitor {
                    let _ = window.hide();
                    api.prevent_close();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Mogo's Stat");
}
