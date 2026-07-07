//! Tauri IPC commands, the entire surface the frontend talks to.

use std::sync::Arc;

use disksight_core::analyzer::reports::{self, RecommendationGroup, Summary, TopFile};
use disksight_core::profiles::{detector, Classification};
use disksight_core::{scan, Classifier, ScanOptions};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::state::{AnalyzedScan, AppState};

#[derive(Serialize)]
pub struct DriveInfo {
    pub path: String,
    pub name: String,
    pub total: u64,
    pub free: u64,
}

#[tauri::command]
pub fn list_drives() -> Vec<DriveInfo> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .iter()
        .map(|d| DriveInfo {
            path: d.mount_point().display().to_string(),
            name: d.name().to_string_lossy().into_owned(),
            total: d.total_space(),
            free: d.available_space(),
        })
        .collect()
}

#[tauri::command]
pub async fn start_scan(
    path: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Summary, String> {
    {
        let mut scanning = state.scanning.lock().unwrap();
        if *scanning {
            return Err("a scan is already running".into());
        }
        *scanning = true;
    }

    let engine = state.engine.clone();
    let emitter = app.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let result = scan(&path, &ScanOptions::default(), |p| {
            let _ = emitter.emit("scan-progress", p);
        })
        .map_err(|e| e.to_string())?;
        let classified = Classifier::classify(&engine, &result);
        let children = result.build_child_index();
        let summary = reports::summarize(&engine, &result, &classified);
        Ok::<_, String>((
            AnalyzedScan {
                result,
                classified,
                children,
            },
            summary,
        ))
    })
    .await
    .map_err(|e| e.to_string())?;

    *state.scanning.lock().unwrap() = false;
    let (analyzed, summary) = outcome?;
    *state.scan.lock().unwrap() = Some(Arc::new(analyzed));
    let _ = app.emit("scan-complete", &summary);
    Ok(summary)
}

#[derive(Serialize)]
pub struct TreemapNode {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub file_count: u64,
    pub classification: Option<Classification>,
    pub unknown: bool,
    pub children: Vec<TreemapNode>,
    /// Bytes of children too small (or too many) to render individually.
    pub other_size: u64,
}

/// Nested treemap data for a subtree, `max_depth` levels deep, keeping at
/// most `max_children` largest children per directory.
#[tauri::command]
pub fn get_treemap(
    node: Option<u32>,
    max_depth: u32,
    max_children: usize,
    state: State<'_, AppState>,
) -> Result<TreemapNode, String> {
    let analyzed = state.current()?;
    let root = node.unwrap_or(0);
    if root as usize >= analyzed.result.nodes.len() {
        return Err("invalid node id".into());
    }
    Ok(build_treemap(
        &analyzed,
        &state.engine,
        root,
        max_depth,
        max_children.clamp(1, 500),
    ))
}

fn build_treemap(
    analyzed: &AnalyzedScan,
    engine: &disksight_core::ProfileEngine,
    idx: u32,
    depth: u32,
    max_children: usize,
) -> TreemapNode {
    let node = &analyzed.result.nodes[idx as usize];
    let unknown = analyzed.classified.is_unknown(idx);
    let classification = if unknown {
        None
    } else {
        Some(analyzed.classified.classification(engine, idx))
    };

    let mut children = Vec::new();
    let mut other_size = 0u64;
    if node.is_dir && depth > 0 {
        let mut kid_ids: Vec<u32> = analyzed.children[idx as usize].clone();
        kid_ids.sort_by_key(|&k| std::cmp::Reverse(analyzed.result.nodes[k as usize].size));
        for (i, kid) in kid_ids.into_iter().enumerate() {
            if i < max_children {
                children.push(build_treemap(
                    analyzed,
                    engine,
                    kid,
                    depth - 1,
                    max_children,
                ));
            } else {
                other_size += analyzed.result.nodes[kid as usize].size;
            }
        }
    }

    TreemapNode {
        id: idx,
        name: node.name.clone(),
        size: node.size,
        is_dir: node.is_dir,
        file_count: node.file_count,
        classification,
        unknown,
        children,
        other_size,
    }
}

#[derive(Serialize)]
pub struct NodeDetails {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub file_count: u64,
    pub modified: i64,
    pub accessed: i64,
    pub created: i64,
    pub classification: Option<Classification>,
    pub unknown: bool,
    pub inherited: bool,
    pub app_name: Option<String>,
    pub app_id: Option<String>,
    pub category: Option<String>,
    pub description: Option<String>,
    pub consequences: Option<String>,
    pub regeneration: Option<String>,
    pub typical_size: Option<String>,
    pub confidence: Option<String>,
    pub source: Option<String>,
    /// Ancestor chain (id, name) from root to this node, for breadcrumbs.
    pub ancestors: Vec<(u32, String)>,
}

#[tauri::command]
pub fn get_node_details(node: u32, state: State<'_, AppState>) -> Result<NodeDetails, String> {
    let analyzed = state.current()?;
    let engine = &state.engine;
    let nodes = &analyzed.result.nodes;
    if node as usize >= nodes.len() {
        return Err("invalid node id".into());
    }
    let n = &nodes[node as usize];

    let mut ancestors = Vec::new();
    let mut cur = n.parent;
    while let Some(p) = cur {
        ancestors.push((p, nodes[p as usize].name.clone()));
        cur = nodes[p as usize].parent;
    }
    ancestors.reverse();

    let m = analyzed.classified.matches[node as usize];
    let (rule, profile) = match m {
        Some(mi) => (
            Some(engine.rule(mi.compiled_idx)),
            Some(engine.profile_of(mi.compiled_idx)),
        ),
        None => (None, None),
    };

    Ok(NodeDetails {
        id: node,
        name: n.name.clone(),
        path: analyzed.result.full_path(node),
        size: n.size,
        is_dir: n.is_dir,
        file_count: n.file_count,
        modified: n.modified,
        accessed: n.accessed,
        created: n.created,
        classification: rule.map(|r| r.classification),
        unknown: m.is_none(),
        inherited: m.map(|mi| mi.inherited).unwrap_or(false),
        app_name: profile.map(|p| p.app.name.clone()),
        app_id: profile.map(|p| p.app.id.clone()),
        category: rule.map(|r| format!("{:?}", r.category).to_lowercase()),
        description: rule.map(|r| r.description.clone()),
        consequences: rule.and_then(|r| r.consequences.clone()),
        regeneration: rule.and_then(|r| r.regeneration.clone()),
        typical_size: rule.and_then(|r| r.typical_size.clone()),
        confidence: rule.map(|r| format!("{:?}", r.confidence).to_lowercase()),
        source: rule.and_then(|r| r.source.clone()),
        ancestors,
    })
}

#[tauri::command]
pub fn get_recommendations(state: State<'_, AppState>) -> Result<Vec<RecommendationGroup>, String> {
    let analyzed = state.current()?;
    Ok(reports::recommendation_groups(
        &state.engine,
        &analyzed.result,
        &analyzed.classified,
    ))
}

#[tauri::command]
pub fn get_top_files(limit: usize, state: State<'_, AppState>) -> Result<Vec<TopFile>, String> {
    let analyzed = state.current()?;
    Ok(reports::top_files(
        &state.engine,
        &analyzed.result,
        &analyzed.classified,
        limit.clamp(1, 5000),
    ))
}

#[derive(Serialize)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub description: Option<String>,
    pub website: Option<String>,
    pub installed: bool,
    pub rule_count: usize,
}

#[tauri::command]
pub fn get_apps(state: State<'_, AppState>) -> Vec<AppInfo> {
    state
        .engine
        .profiles
        .iter()
        .map(|p| {
            let det = detector::detect(p);
            AppInfo {
                id: p.app.id.clone(),
                name: p.app.name.clone(),
                category: p.app.category.clone(),
                description: p.app.description.clone(),
                website: p.app.website.clone(),
                installed: det.installed,
                rule_count: p.paths.len(),
            }
        })
        .collect()
}

/// Export the full classified file list as CSV into the user's Downloads
/// folder. Returns the path of the written file.
#[tauri::command]
pub fn export_csv(state: State<'_, AppState>) -> Result<String, String> {
    use std::io::Write;

    let analyzed = state.current()?;
    let engine = &state.engine;

    let downloads = std::env::var("USERPROFILE")
        .map(|home| std::path::PathBuf::from(home).join("Downloads"))
        .map_err(|_| "cannot locate the Downloads folder".to_string())?;
    let dir = if downloads.exists() {
        downloads
    } else {
        std::env::temp_dir()
    };
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let out_path = dir.join(format!("disksight-{stamp}.csv"));

    let file = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let mut w = std::io::BufWriter::new(file);
    writeln!(
        w,
        "path,size_bytes,classification,app,category,created,modified,accessed"
    )
    .map_err(|e| e.to_string())?;

    for (i, node) in analyzed.result.nodes.iter().enumerate() {
        if node.is_dir {
            continue;
        }
        let i = i as u32;
        let m = analyzed.classified.matches[i as usize];
        let (classification, app, category) = match m {
            Some(mi) => {
                let rule = engine.rule(mi.compiled_idx);
                (
                    format!("{:?}", rule.classification).to_lowercase(),
                    engine.profile_of(mi.compiled_idx).app.name.clone(),
                    format!("{:?}", rule.category).to_lowercase(),
                )
            }
            None => ("unknown".to_string(), String::new(), String::new()),
        };
        writeln!(
            w,
            "{},{},{},{},{},{},{},{}",
            csv_escape(&analyzed.result.full_path(i)),
            node.size,
            classification,
            csv_escape(&app),
            category,
            iso_date(node.created),
            iso_date(node.modified),
            iso_date(node.accessed),
        )
        .map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(out_path.display().to_string())
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn iso_date(unix_seconds: i64) -> String {
    if unix_seconds == 0 {
        return String::new();
    }
    chrono::DateTime::from_timestamp(unix_seconds, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// Open Windows Explorer with the given file/folder selected.
/// Read-only from the filesystem's perspective, Phase 1 never modifies disk.
#[tauri::command]
pub fn open_in_explorer(path: String) -> Result<(), String> {
    if !std::path::Path::new(&path).exists() {
        return Err("path no longer exists".into());
    }
    std::process::Command::new("explorer")
        .arg(format!("/select,{path}"))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
