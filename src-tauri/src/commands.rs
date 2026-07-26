//! Tauri IPC commands, the entire surface the frontend talks to.

use std::sync::Arc;

use mogos_stat_core::analyzer::duplicates::{self, DuplicateOptions, DuplicateSet};
use mogos_stat_core::analyzer::reports::{self, FileQuery, RecommendationGroup, Summary, TopFile};
use mogos_stat_core::cleaner::quarantine::{
    self as quarantine, BatchView, CleanReport, CleanRequest, ItemOutcome, PurgeSummary,
    SkippedPath,
};
use mogos_stat_core::profiles::{detector, Classification, Confidence, RuleCategory};
use mogos_stat_core::{scan_auto, Classifier, ScanOptions};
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
    let started_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let engine = state.engine.clone();
    let emitter = app.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let result = scan_auto(&path, &ScanOptions::default(), |p| {
            let _ = emitter.emit("scan-progress", p);
        })
        .map_err(|e| e.to_string())?;
        let classified = Classifier::classify(&engine, &result);
        let mut children = result.build_child_index();
        for kids in &mut children {
            kids.sort_by_key(|&k| std::cmp::Reverse(result.nodes[k as usize].size));
        }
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
    .await;

    // Store the result while the scanning flag is still held so a second
    // scan admitted after the flag drops can never interleave with this
    // one's final write; then release the flag on every path, including a
    // panic in the scan thread (the join error) - otherwise later scans
    // would be rejected with "already running" until the app restarts.
    let final_result = outcome
        .map_err(|e| e.to_string())
        .and_then(|inner| inner)
        .map(|(analyzed, summary)| {
            *state.scan.lock().unwrap() = Some(Arc::new(analyzed));
            if let Some(db) = &state.db {
                let (free, total) = drive_space_for(&summary.root_path);
                if let Err(e) = db
                    .lock()
                    .unwrap()
                    .record_scan(&summary, started_at, free, total)
                {
                    eprintln!("failed to record scan history: {e}");
                }
            }
            let _ = app.emit("scan-complete", &summary);
            summary
        });
    *state.scanning.lock().unwrap() = false;
    final_result
}

/// Free/total bytes of the drive hosting a path (longest mount prefix wins,
/// so volumes mounted into folders resolve correctly).
fn drive_space_for(path: &str) -> (Option<i64>, Option<i64>) {
    let path_lower = path.to_lowercase();
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let best = disks
        .iter()
        .filter(|d| {
            let mount = d.mount_point().display().to_string().to_lowercase();
            path_lower.starts_with(&mount)
        })
        .max_by_key(|d| d.mount_point().as_os_str().len());
    match best {
        Some(d) => (
            Some(d.available_space() as i64),
            Some(d.total_space() as i64),
        ),
        None => (None, None),
    }
}

/// Recorded scan history, newest first, optionally for one root path.
#[tauri::command]
pub fn get_scan_history(
    root: Option<String>,
    limit: usize,
    state: State<'_, AppState>,
) -> Result<Vec<mogos_stat_core::db::ScanRecord>, String> {
    let Some(db) = &state.db else {
        return Ok(Vec::new());
    };
    db.lock()
        .unwrap()
        .history(root.as_deref(), limit.clamp(1, 500))
        .map_err(|e| e.to_string())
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
    /// Age timestamp for the age color mode: last-access when the machine
    /// tracks it reliably, otherwise modified time. 0 = unknown.
    pub age_ts: i64,
    pub children: Vec<TreemapNode>,
    /// Bytes of children too small (or too many) to render individually.
    pub other_size: u64,
}

/// Nested treemap data for a subtree, `max_depth` levels deep, keeping at
/// most `max_children` largest children per directory.
///
/// Async so the whole-arena walk runs off the main thread; a synchronous
/// command would freeze the window on large scans (Tauri v2 runs sync
/// commands on the main thread).
#[tauri::command]
pub async fn get_treemap(
    node: Option<u32>,
    max_depth: u32,
    max_children: usize,
    state: State<'_, AppState>,
) -> Result<TreemapNode, String> {
    let analyzed = state.current()?;
    let engine = state.engine.clone();
    let root = node.unwrap_or(0);
    if root as usize >= analyzed.result.nodes.len() {
        return Err("invalid node id".into());
    }
    let use_access = mogos_stat_core::last_access_times_reliable();
    tauri::async_runtime::spawn_blocking(move || {
        build_treemap(
            &analyzed,
            &engine,
            root,
            max_depth,
            max_children.clamp(1, 500),
            use_access,
        )
    })
    .await
    .map_err(|e| e.to_string())
}

fn build_treemap(
    analyzed: &AnalyzedScan,
    engine: &mogos_stat_core::ProfileEngine,
    idx: u32,
    depth: u32,
    max_children: usize,
    use_access: bool,
) -> TreemapNode {
    let node = &analyzed.result.nodes[idx as usize];
    let unknown = analyzed.classified.is_unknown(idx);
    let classification = if unknown {
        None
    } else {
        Some(analyzed.classified.classification(engine, idx))
    };
    let age_ts = {
        let preferred = if use_access {
            node.accessed
        } else {
            node.modified
        };
        if preferred != 0 {
            preferred
        } else {
            node.modified
        }
    };

    let mut children = Vec::new();
    let mut other_size = 0u64;
    if node.is_dir && depth > 0 {
        // The child index is pre-sorted by size descending at scan time,
        // so no clone or sort per navigation.
        for (i, &kid) in analyzed.children[idx as usize].iter().enumerate() {
            if i < max_children {
                children.push(build_treemap(
                    analyzed,
                    engine,
                    kid,
                    depth - 1,
                    max_children,
                    use_access,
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
        age_ts,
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
    /// Serialized through serde (kebab-case), matching RecommendationGroup,
    /// so both IPC surfaces speak one encoding.
    pub category: Option<RuleCategory>,
    pub description: Option<String>,
    pub consequences: Option<String>,
    pub regeneration: Option<String>,
    pub typical_size: Option<String>,
    pub confidence: Option<Confidence>,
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
        category: rule.map(|r| r.category),
        description: rule.map(|r| r.description.clone()),
        consequences: rule.and_then(|r| r.consequences.clone()),
        regeneration: rule.and_then(|r| r.regeneration.clone()),
        typical_size: rule.and_then(|r| r.typical_size.clone()),
        confidence: rule.map(|r| r.confidence),
        source: rule.and_then(|r| r.source.clone()),
        ancestors,
    })
}

#[tauri::command]
pub async fn get_recommendations(
    state: State<'_, AppState>,
) -> Result<Vec<RecommendationGroup>, String> {
    let analyzed = state.current()?;
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reports::recommendation_groups(&engine, &analyzed.result, &analyzed.classified)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Filtered file listing over the entire scan, not just the biggest N.
#[tauri::command]
pub async fn query_files(
    query: FileQuery,
    state: State<'_, AppState>,
) -> Result<Vec<TopFile>, String> {
    let analyzed = state.current()?;
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reports::query_files(&engine, &analyzed.result, &analyzed.classified, &query)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Whether last-access timestamps are trustworthy on this machine. When
/// false the UI ages files by modified time and says so.
#[tauri::command]
pub fn access_times_reliable() -> bool {
    mogos_stat_core::last_access_times_reliable()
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

/// Async: detection touches the registry, the filesystem, and a process
/// snapshot, none of which belongs on the main thread.
#[tauri::command]
pub async fn get_apps(state: State<'_, AppState>) -> Result<Vec<AppInfo>, String> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let running = running_process_names();
        engine
            .profiles
            .iter()
            .map(|p| {
                let det = detector::detect_with_processes(p, Some(&running));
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
    })
    .await
    .map_err(|e| e.to_string())
}

/// Lowercase executable names of all running processes.
fn running_process_names() -> std::collections::HashSet<String> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_lowercase())
        .collect()
}

/// Export the full classified file list as CSV into the user's Downloads
/// folder. Returns the path of the written file. Async + spawn_blocking so
/// a multi-million-row export never freezes the window.
#[tauri::command]
pub async fn export_csv(state: State<'_, AppState>) -> Result<String, String> {
    let analyzed = state.current()?;
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || write_csv(&analyzed, &engine))
        .await
        .map_err(|e| e.to_string())?
}

/// A fresh `mogostat-<stamp>.<ext>` path in Downloads (temp dir fallback);
/// same-second exports get a numeric suffix instead of overwriting.
fn export_path(extension: &str) -> std::path::PathBuf {
    let dir = std::env::var("USERPROFILE")
        .map(|home| std::path::PathBuf::from(home).join("Downloads"))
        .ok()
        .filter(|d| d.exists())
        .unwrap_or_else(std::env::temp_dir);
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut out_path = dir.join(format!("mogostat-{stamp}.{extension}"));
    let mut n = 1;
    while out_path.exists() {
        out_path = dir.join(format!("mogostat-{stamp}-{n}.{extension}"));
        n += 1;
    }
    out_path
}

fn write_csv(
    analyzed: &AnalyzedScan,
    engine: &mogos_stat_core::ProfileEngine,
) -> Result<String, String> {
    use std::io::Write;

    let out_path = export_path("csv");

    let file = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let mut w = std::io::BufWriter::new(file);
    // UTF-8 BOM so Excel decodes non-ASCII paths correctly.
    w.write_all(&[0xEF, 0xBB, 0xBF])
        .map_err(|e| e.to_string())?;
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
                    enum_str(&rule.classification),
                    engine.profile_of(mi.compiled_idx).app.name.clone(),
                    enum_str(&rule.category),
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

/// Export the full structured report (summary, recommendations, largest
/// files) as JSON, matching the CLI's `--json` shape.
#[tauri::command]
pub async fn export_json(state: State<'_, AppState>) -> Result<String, String> {
    let analyzed = state.current()?;
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let summary = reports::summarize(&engine, &analyzed.result, &analyzed.classified);
        let groups =
            reports::recommendation_groups(&engine, &analyzed.result, &analyzed.classified);
        let top = reports::top_files(&engine, &analyzed.result, &analyzed.classified, 500);
        let out = serde_json::json!({
            "summary": summary,
            "recommendations": groups,
            "top_files": top,
        });
        let out_path = export_path("json");
        std::fs::write(
            &out_path,
            serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        Ok(out_path.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Export a self-contained HTML report suitable for sharing or printing.
#[tauri::command]
pub async fn export_html(state: State<'_, AppState>) -> Result<String, String> {
    let analyzed = state.current()?;
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let html = build_html_report(&analyzed, &engine);
        let out_path = export_path("html");
        std::fs::write(&out_path, html).map_err(|e| e.to_string())?;
        Ok(out_path.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn build_html_report(analyzed: &AnalyzedScan, engine: &mogos_stat_core::ProfileEngine) -> String {
    use std::fmt::Write;

    let summary = reports::summarize(engine, &analyzed.result, &analyzed.classified);
    let groups = reports::recommendation_groups(engine, &analyzed.result, &analyzed.classified);
    let top = reports::top_files(engine, &analyzed.result, &analyzed.classified, 50);

    // Per-app totals across all matched groups.
    let mut per_app: std::collections::HashMap<&str, u64> = std::collections::HashMap::new();
    for g in &groups {
        *per_app.entry(g.app_name.as_str()).or_default() += g.total_size;
    }
    let mut per_app: Vec<(&str, u64)> = per_app.into_iter().collect();
    per_app.sort_by_key(|&(_, size)| std::cmp::Reverse(size));

    let total = summary.total_size.max(1);
    let pct = |part: u64| (part as f64 / total as f64 * 100.0).min(100.0);
    let mut html = String::new();
    let _ = write!(
        html,
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Mogo's Stat report: {root}</title>
<style>
body{{font-family:'Segoe UI',system-ui,sans-serif;margin:2rem auto;max-width:960px;color:#1c2330;padding:0 1rem}}
h1{{font-size:1.4rem}} h2{{font-size:1.1rem;margin-top:2rem}}
table{{border-collapse:collapse;width:100%;font-size:.85rem}}
th,td{{text-align:left;padding:.35rem .5rem;border-bottom:1px solid #e2e6ee;word-break:break-all}}
td.num,th.num{{text-align:right;white-space:nowrap}}
.bar{{display:flex;height:18px;border-radius:5px;overflow:hidden;margin:.5rem 0 .25rem}}
.legend{{font-size:.8rem;color:#5a6478}}
.badge{{display:inline-block;padding:.05rem .5rem;border-radius:9px;color:#fff;font-size:.72rem}}
.cards{{display:flex;gap:1rem;flex-wrap:wrap;margin:1rem 0}}
.card{{border:1px solid #e2e6ee;border-radius:8px;padding:.7rem 1rem;min-width:130px}}
.card b{{font-size:1.15rem}} .card div{{font-size:.75rem;color:#5a6478}}
footer{{margin-top:2.5rem;font-size:.75rem;color:#8a93a6}}
</style></head><body>
<h1>Mogo's Stat report</h1>
<p>{root} scanned {date} in {dur:.1}s</p>
<div class="cards">
<div class="card"><b>{total_h}</b><div>total scanned</div></div>
<div class="card"><b>{files}</b><div>files</div></div>
<div class="card"><b>{safe_h}</b><div>safe to delete</div></div>
<div class="card"><b>{caution_h}</b><div>review first</div></div>
</div>
<div class="bar">
<div style="width:{safe_p:.2}%;background:#2fa872"></div>
<div style="width:{caution_p:.2}%;background:#d9a13b"></div>
<div style="width:{keep_p:.2}%;background:#c25450"></div>
<div style="width:{unknown_p:.2}%;background:#6b7280"></div>
</div>
<div class="legend">green: safe · amber: review first · red: keep · gray: unknown (kept)</div>
"#,
        root = html_escape(&summary.root_path),
        date = chrono::Local::now().format("%Y-%m-%d %H:%M"),
        dur = summary.duration_ms as f64 / 1000.0,
        total_h = human_bytes(summary.total_size),
        files = summary.total_files,
        safe_h = human_bytes(summary.safe_size),
        caution_h = human_bytes(summary.caution_size),
        safe_p = pct(summary.safe_size),
        caution_p = pct(summary.caution_size),
        keep_p = pct(summary.keep_size),
        unknown_p = pct(summary.unknown_size),
    );

    let _ = write!(html, "<h2>Cleanup recommendations</h2><table><tr><th>Risk</th><th>App</th><th>What</th><th class=num>Size</th></tr>");
    for g in groups.iter().take(25) {
        let (color, label) = match g.classification {
            Classification::Safe => ("#2fa872", "safe"),
            Classification::Caution => ("#d9a13b", "review"),
            Classification::Keep => ("#c25450", "keep"),
        };
        let _ = write!(
            html,
            "<tr><td><span class=badge style=\"background:{color}\">{label}</span></td><td>{}</td><td>{}</td><td class=num>{}</td></tr>",
            html_escape(&g.app_name),
            html_escape(&g.description),
            human_bytes(g.total_size),
        );
    }
    let _ = write!(html, "</table><h2>Space by application</h2><table><tr><th>App</th><th class=num>Matched data</th></tr>");
    for (app, size) in per_app.iter().take(20) {
        let _ = write!(
            html,
            "<tr><td>{}</td><td class=num>{}</td></tr>",
            html_escape(app),
            human_bytes(*size)
        );
    }
    let _ = write!(
        html,
        "</table><h2>Largest files</h2><table><tr><th>Path</th><th class=num>Size</th></tr>"
    );
    for f in &top {
        let _ = write!(
            html,
            "<tr><td>{}</td><td class=num>{}</td></tr>",
            html_escape(&f.path),
            human_bytes(f.size)
        );
    }
    let _ = write!(
        html,
        "</table><footer>Generated by Mogo's Stat. Unknown files are always classified keep; \
         cleaning moves files to quarantine before any permanent deletion.</footer></body></html>"
    );
    html
}

/// Read a response body with a hard byte ceiling, so a hostile or broken
/// server cannot stream until memory runs out.
fn read_capped(resp: ureq::Response, limit: usize, what: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("cannot read {what}: {e}"))?;
    if buf.len() > limit {
        return Err(format!("{what} is larger than {limit} bytes; refusing"));
    }
    Ok(buf)
}

/// Download updated app profiles from the configured index URL into the
/// override directory.
///
/// A profile decides which paths are classified `safe`, and everything
/// `safe` is offered for one-click cleaning, so an attacker who chooses the
/// profile set chooses what gets deleted. Downloads are therefore accepted
/// only when: the URL is https, the index carries a valid signature from
/// this build's profile key, and each file matches the SHA-256 the signed
/// index commits to. See `mogos_stat_core::profiles::update`.
///
/// The verified set is then parse + glob-compile checked BEFORE anything is
/// written, so a valid-but-broken update cannot brick the engine either.
/// Changes apply on the next launch.
#[tauri::command]
pub async fn update_profiles(state: State<'_, AppState>) -> Result<String, String> {
    use mogos_stat_core::profiles::update;

    // Fail before touching the network if this build cannot verify anything.
    update::trusted_key().map_err(|e| e.to_string())?;

    let url = {
        let db = state.db()?;
        let db = db.lock().unwrap();
        db.get_setting("profile_update_url")
            .map_err(|e| e.to_string())?
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| {
                "no update source configured; set profile_update_url in settings".to_string()
            })?
    };
    update::require_https(&url).map_err(|e| e.to_string())?;

    tauri::async_runtime::spawn_blocking(move || {
        // The detached signature lives beside the index. Fetching it first
        // means a server that cannot produce one costs us nothing else.
        let sig_url = format!("{url}.sig");
        let signature = ureq::get(&sig_url)
            .call()
            .map_err(|e| format!("cannot fetch the index signature: {e}"))
            .and_then(|r| read_capped(r, 512, "the index signature"))
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))?;

        let index_bytes = ureq::get(&url)
            .call()
            .map_err(|e| format!("cannot fetch profile index: {e}"))
            .and_then(|r| read_capped(r, 512 * 1024, "the profile index"))?;

        // Everything past this line is attributable to the profile key.
        let index = update::verify_index(&index_bytes, &signature).map_err(|e| e.to_string())?;

        let mut downloaded: Vec<(String, String)> = Vec::new();
        for entry in &index.profiles {
            // Re-checked here even though verify_index validated the whole
            // index: this is the value actually used to build the path.
            let name = update::safe_profile_name(&entry.name).map_err(|e| e.to_string())?;
            let bytes = ureq::get(&entry.url)
                .call()
                .map_err(|e| format!("cannot fetch {name}: {e}"))
                .and_then(|r| read_capped(r, 1024 * 1024, name))?;
            update::verify_profile_bytes(entry, &bytes).map_err(|e| e.to_string())?;
            let text = String::from_utf8(bytes)
                .map_err(|_| format!("{name} is not valid UTF-8; refusing"))?;
            downloaded.push((name.to_string(), text));
        }

        // Validate the exact set the next launch would load.
        let layered = mogos_stat_core::profiles::parser::layer_sources(
            &crate::embedded_sources(),
            &downloaded,
        );
        let profiles = mogos_stat_core::profiles::parser::parse_profiles(&layered)
            .map_err(|e| format!("update rejected, profiles do not parse: {e}"))?;
        mogos_stat_core::ProfileEngine::compile(profiles)
            .map_err(|e| format!("update rejected, patterns do not compile: {e}"))?;

        let dir = crate::override_profiles_dir()
            .ok_or_else(|| "cannot locate the profile override directory".to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for (name, text) in &downloaded {
            // `name` passed safe_profile_name, so this join stays inside dir.
            std::fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
        }
        Ok(format!(
            "{} signed profile(s) updated; restart Mogo's Stat to apply them",
            downloaded.len()
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether this build carries a profile-signing key, so the UI can disable
/// the update button instead of offering an action that always fails.
#[tauri::command]
pub fn profile_updates_available() -> bool {
    mogos_stat_core::profiles::update::updates_available()
}

/// Serialize a unit enum through serde, so CSV and IPC always agree on the
/// string form (lowercase/kebab-case per the type's serde attributes).
fn enum_str<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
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

/// Move scan nodes into quarantine. Policy gate: only nodes classified
/// safe or caution may be cleaned; keep and unknown nodes are refused here,
/// and the engine additionally refuses forbidden system paths. Nothing is
/// deleted; files move to the per-volume quarantine folder.
#[tauri::command]
pub async fn clean_nodes(
    node_ids: Vec<u32>,
    label: String,
    state: State<'_, AppState>,
) -> Result<CleanReport, String> {
    let analyzed = state.current()?;
    let engine = state.engine.clone();
    let db = state.db()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut refused: Vec<SkippedPath> = Vec::new();
        let mut requests: Vec<CleanRequest> = Vec::new();
        for id in node_ids {
            if id as usize >= analyzed.result.nodes.len() {
                refused.push(SkippedPath {
                    path: format!("node {id}"),
                    reason: "invalid node id".into(),
                });
                continue;
            }
            let path = analyzed.result.full_path(id);
            if analyzed.classified.is_unknown(id) {
                refused.push(SkippedPath {
                    path,
                    reason: "unknown files are never cleaned".into(),
                });
                continue;
            }
            if analyzed.classified.classification(&engine, id) == Classification::Keep {
                refused.push(SkippedPath {
                    path,
                    reason: "files classified keep are never cleaned".into(),
                });
                continue;
            }
            requests.push(CleanRequest {
                path: std::path::PathBuf::from(path),
                size_hint: Some(analyzed.result.nodes[id as usize].size),
            });
        }

        let db = db.lock().unwrap();
        let grace = quarantine::grace_days(&db);
        let mut report = quarantine::quarantine_paths(
            &db,
            &label,
            Some(&analyzed.result.root_path),
            &requests,
            grace,
            None,
        )
        .map_err(|e| e.to_string())?;
        report.skipped.extend(refused);
        Ok(report)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct QuarantineView {
    pub batches: Vec<BatchView>,
    pub pending_total: u64,
    pub grace_days: u32,
}

#[tauri::command]
pub async fn get_quarantine(state: State<'_, AppState>) -> Result<QuarantineView, String> {
    let Some(db) = state.db.clone() else {
        return Ok(QuarantineView {
            batches: Vec::new(),
            pending_total: 0,
            grace_days: quarantine::DEFAULT_GRACE_DAYS,
        });
    };
    tauri::async_runtime::spawn_blocking(move || {
        let db = db.lock().unwrap();
        Ok(QuarantineView {
            batches: quarantine::list_quarantine(&db).map_err(|e| e.to_string())?,
            pending_total: db
                .quarantine_pending_total()
                .map_err(|e| e.to_string())?
                .max(0) as u64,
            grace_days: quarantine::grace_days(&db),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn restore_quarantine(
    item_ids: Vec<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<ItemOutcome>, String> {
    let db = state.db()?;
    tauri::async_runtime::spawn_blocking(move || {
        quarantine::restore_items(&db.lock().unwrap(), &item_ids).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn purge_quarantine(
    item_ids: Vec<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<ItemOutcome>, String> {
    let db = state.db()?;
    tauri::async_runtime::spawn_blocking(move || {
        quarantine::purge_items(&db.lock().unwrap(), &item_ids).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Purge batches whose grace period has passed. Called by the frontend on
/// startup; the returned summary drives the "auto-purged N" notice.
#[tauri::command]
pub async fn purge_expired_quarantine(state: State<'_, AppState>) -> Result<PurgeSummary, String> {
    let Some(db) = state.db.clone() else {
        return Ok(PurgeSummary {
            purged_count: 0,
            purged_bytes: 0,
        });
    };
    tauri::async_runtime::spawn_blocking(move || {
        quarantine::purge_expired(&db.lock().unwrap()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Confirmed duplicate sets across the whole scan, biggest waste first.
/// Emits `dup-progress` events while hashing.
#[tauri::command]
pub async fn find_duplicates(
    min_size: u64,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Vec<DuplicateSet>, String> {
    let analyzed = state.current()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut sets = duplicates::find_duplicates(
            &analyzed.result,
            &DuplicateOptions {
                min_size: min_size.max(1),
            },
            |p| {
                let _ = app.emit("dup-progress", p);
            },
        );
        sets.truncate(200);
        sets
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_setting_value(
    key: String,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let Some(db) = &state.db else {
        return Ok(None);
    };
    db.lock()
        .unwrap()
        .get_setting(&key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_setting_value(
    key: String,
    value: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let db = state.db()?;
    let db = db.lock().unwrap();
    db.set_setting(&key, &value).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_grace_days(days: u32, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db()?;
    let db = db.lock().unwrap();
    db.set_setting("grace_days", &days.to_string())
        .map_err(|e| e.to_string())
}

/// `%SystemRoot%\explorer.exe`, falling back to the documented default when
/// the variable is missing rather than to a relative name.
#[cfg(windows)]
fn explorer_path() -> std::path::PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    std::path::PathBuf::from(root).join("explorer.exe")
}

#[cfg(not(windows))]
fn explorer_path() -> std::path::PathBuf {
    std::path::PathBuf::from("explorer")
}

/// Open Windows Explorer with the given file/folder selected.
/// Read-only from the filesystem's perspective, Phase 1 never modifies disk.
#[tauri::command]
pub fn open_in_explorer(path: String) -> Result<(), String> {
    if !std::path::Path::new(&path).exists() {
        return Err("path no longer exists".into());
    }
    // Absolute path, never a bare name: CreateProcess searches the current
    // directory ahead of most of PATH, so `Command::new("explorer")` runs a
    // planted explorer.exe if the app was ever launched from a directory an
    // attacker can write to.
    let mut cmd = std::process::Command::new(explorer_path());
    #[cfg(windows)]
    {
        // The path must be quoted inside the /select argument or Explorer
        // splits it at commas; raw_arg bypasses std's own quoting, which
        // would otherwise wrap the whole argument in another pair of quotes.
        use std::os::windows::process::CommandExt;
        // Double any trailing backslashes so they don't escape the closing
        // quote (2n backslashes before a quote parse as n literal ones).
        let trailing = path.len() - path.trim_end_matches('\\').len();
        let quoted = format!("\"{}{}\"", path, "\\".repeat(trailing));
        if std::path::Path::new(&path).parent().is_none() {
            // Drive roots have no parent window to /select them in; open
            // the drive itself instead.
            cmd.raw_arg(quoted);
        } else {
            cmd.raw_arg(format!("/select,{quoted}"));
        }
    }
    #[cfg(not(windows))]
    {
        cmd.arg(format!("/select,{path}"));
    }
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}
