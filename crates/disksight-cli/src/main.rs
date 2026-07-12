//! disksight-cli: exercise the DiskSight engine without the GUI.

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use disksight_core::analyzer::reports;
use disksight_core::profiles::{detector, parser, Classification, ProfileEngine};
use disksight_core::{scan_auto, Classifier, ScanOptions};

#[derive(Parser)]
#[command(
    name = "disksight",
    version,
    about = "DiskSight engine CLI: scan a path and get app-aware cleanup recommendations"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Scan a drive or directory and print classified recommendations
    Scan {
        /// Drive or directory to scan, e.g. C:\ or %LOCALAPPDATA%
        path: String,
        /// Number of largest files to list
        #[arg(long, default_value_t = 15)]
        top: usize,
        /// Emit the full report as JSON instead of text
        #[arg(long)]
        json: bool,
        /// Directory containing app profile YAML files
        #[arg(long)]
        profiles: Option<PathBuf>,
        /// Follow symlinks and junctions (may double-count linked content)
        #[arg(long)]
        follow_links: bool,
        /// Skip the MFT fast path and always walk directories
        #[arg(long)]
        no_mft: bool,
    },
    /// List loaded app profiles and whether each app is installed
    Profiles {
        /// Directory containing app profile YAML files
        #[arg(long)]
        profiles: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Scan {
            path,
            top,
            json,
            profiles,
            follow_links,
            no_mft,
        } => cmd_scan(&path, top, json, profiles, follow_links, no_mft),
        Command::Profiles { profiles } => cmd_profiles(profiles),
    }
}

/// Default to the workspace profiles/ directory when it exists (developer
/// checkout), otherwise ./profiles relative to the working directory.
fn profiles_dir(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir;
    }
    let workspace = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../profiles"));
    if workspace.exists() {
        workspace
    } else {
        PathBuf::from("profiles")
    }
}

fn load_engine(dir: &PathBuf) -> Result<ProfileEngine> {
    let profiles = parser::load_profiles_dir(dir)
        .with_context(|| format!("loading profiles from {}", dir.display()))?;
    ProfileEngine::compile(profiles).context("compiling profiles")
}

fn cmd_profiles(dir: Option<PathBuf>) -> Result<()> {
    let dir = profiles_dir(dir);
    let profiles = parser::load_profiles_dir(&dir)
        .with_context(|| format!("loading profiles from {}", dir.display()))?;
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let running: std::collections::HashSet<String> = sys
        .processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_lowercase())
        .collect();
    let detections = detector::detect_all_with_processes(&profiles, Some(&running));
    println!(
        "{} profiles loaded from {}\n",
        profiles.len(),
        dir.display()
    );
    for (p, d) in profiles.iter().zip(&detections) {
        println!(
            "  {:<28} {:<3} rules   {}",
            p.app.name,
            p.paths.len(),
            if d.installed {
                format!("installed ({})", d.evidence.as_deref().unwrap_or(""))
            } else {
                "not detected".to_string()
            }
        );
    }
    Ok(())
}

fn cmd_scan(
    path: &str,
    top: usize,
    json: bool,
    profiles: Option<PathBuf>,
    follow_links: bool,
    no_mft: bool,
) -> Result<()> {
    let dir = profiles_dir(profiles);
    let engine = load_engine(&dir)?;
    if !engine.skipped_patterns.is_empty() && !json {
        eprintln!(
            "note: {} pattern(s) skipped (env var not set on this machine)",
            engine.skipped_patterns.len()
        );
    }

    // Allow %VAR% in the path argument itself for convenience.
    let path = parser::expand_env(path).unwrap_or_else(|| path.to_string());

    eprintln!("scanning {path} ...");
    let options = ScanOptions {
        follow_links,
        disable_mft: no_mft,
        ..Default::default()
    };
    let result = scan_auto(&path, &options, |p| {
        eprint!(
            "\r  {} entries  {:<60.60}",
            p.entries_scanned, p.current_path
        );
        let _ = std::io::stderr().flush();
    })?;
    eprintln!();

    let classified = Classifier::classify(&engine, &result);
    let summary = reports::summarize(&engine, &result, &classified);
    let groups = reports::recommendation_groups(&engine, &result, &classified);
    let top_files = reports::top_files(&engine, &result, &classified, top);

    if json {
        let out = serde_json::json!({
            "summary": summary,
            "recommendations": groups,
            "top_files": top_files,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    println!("\n== {} ==", summary.root_path);
    println!(
        "  {} in {} files / {} dirs  (scanned in {:.1}s, {} unreadable)",
        human(summary.total_size),
        summary.total_files,
        summary.total_dirs,
        summary.duration_ms as f64 / 1000.0,
        summary.issue_count
    );
    println!(
        "  safe to delete: {}   review first: {}   keep: {}   unknown (kept): {}",
        human(summary.safe_size),
        human(summary.caution_size),
        human(summary.keep_size),
        human(summary.unknown_size)
    );

    if !groups.is_empty() {
        println!("\n== Recommendations ==");
        for g in groups.iter().take(25) {
            let badge = match g.classification {
                Classification::Safe => "SAFE   ",
                Classification::Caution => "REVIEW ",
                Classification::Keep => "KEEP   ",
            };
            println!(
                "  [{badge}] {:>10}  {} - {}",
                human(g.total_size),
                g.app_name,
                g.description
            );
        }
    }

    if !top_files.is_empty() {
        println!("\n== Largest files ==");
        for f in &top_files {
            println!("  {:>10}  {}", human(f.size), f.path);
        }
    }
    Ok(())
}

fn human(bytes: u64) -> String {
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
