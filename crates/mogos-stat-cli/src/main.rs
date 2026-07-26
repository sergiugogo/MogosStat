//! mogos-stat-cli: exercise the Mogo's Stat engine without the GUI.

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use mogos_stat_core::analyzer::reports;
use mogos_stat_core::profiles::{detector, parser, Classification, ProfileEngine};
use mogos_stat_core::{scan_auto, Classifier, ScanOptions};

#[derive(Parser)]
#[command(
    name = "mogostat",
    version,
    about = "Mogo's Stat engine CLI: scan a path and get app-aware cleanup recommendations"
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
    /// Generate the Ed25519 keypair that signs profile updates.
    /// Print-only: the private key is never written to disk by this tool.
    Keygen,
    /// Build and sign a profile update index for a directory of profiles.
    /// Writes `<out>` and `<out>.sig`, the two files the app fetches.
    SignIndex {
        /// Directory containing the profile YAML files to publish
        #[arg(long)]
        profiles: Option<PathBuf>,
        /// Base https URL the profiles will be served from
        #[arg(long)]
        base_url: String,
        /// Where to write the index JSON
        #[arg(long, default_value = "profile-index.json")]
        out: PathBuf,
        /// Hex-encoded signing key; prefer MOGOSTAT_PROFILE_SIGNING_KEY
        #[arg(long, env = "MOGOSTAT_PROFILE_SIGNING_KEY", hide_env_values = true)]
        signing_key: String,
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
        Command::Keygen => cmd_keygen(),
        Command::SignIndex {
            profiles,
            base_url,
            out,
            signing_key,
        } => cmd_sign_index(profiles, &base_url, &out, &signing_key),
    }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Result<Vec<u8>> {
    let s = s.trim();
    anyhow::ensure!(s.len().is_multiple_of(2), "hex string has an odd length");
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).context("invalid hex digit"))
        .collect()
}

/// Generate the profile signing keypair. The public half is compiled into
/// the app; the private half signs indexes and must never be committed.
fn cmd_keygen() -> Result<()> {
    use ed25519_dalek::SigningKey;
    use rand_core::{OsRng, RngCore};

    let mut seed = [0u8; 32];
    OsRng.fill_bytes(&mut seed);
    let signing = SigningKey::from_bytes(&seed);

    println!("Profile signing keypair generated.\n");
    println!("Public key (build the app with this):");
    println!(
        "  MOGOSTAT_PROFILE_PUBKEY={}\n",
        to_hex(signing.verifying_key().as_bytes())
    );
    println!("Private key (keep secret; store in a release secret, never in git):");
    println!("  MOGOSTAT_PROFILE_SIGNING_KEY={}\n", to_hex(&seed));
    println!("Losing the private key means published updates can no longer be signed;");
    println!("leaking it lets anyone publish a profile set that marks any path safe to delete.");
    Ok(())
}

/// Build the index the app fetches: one entry per profile with the SHA-256
/// of its exact bytes, plus a detached signature over the whole index.
fn cmd_sign_index(
    profiles: Option<PathBuf>,
    base_url: &str,
    out: &PathBuf,
    signing_key: &str,
) -> Result<()> {
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};

    anyhow::ensure!(
        base_url.starts_with("https://"),
        "base URL must be https; the app refuses anything else"
    );
    let seed: [u8; 32] = from_hex(signing_key)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("signing key must be 32 bytes (64 hex chars)"))?;
    let signing = SigningKey::from_bytes(&seed);

    let dir = profiles_dir(profiles);
    // Parse and compile before publishing: a set that cannot load would be
    // rejected by every client anyway.
    let parsed = parser::load_profiles_dir(&dir)
        .with_context(|| format!("loading profiles from {}", dir.display()))?;
    ProfileEngine::compile(parsed).context("compiling profiles before signing")?;

    let base = base_url.trim_end_matches('/');
    let mut entries = Vec::new();
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
                .unwrap_or(false)
        })
        .collect();
    names.sort(); // deterministic index for reproducible signatures

    for path in &names {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("profile file name is not valid UTF-8")?;
        // Same rule the app applies when deciding where to write the file.
        mogos_stat_core::profiles::update::safe_profile_name(name)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        entries.push(serde_json::json!({
            "name": name,
            "url": format!("{base}/{name}"),
            "sha256": to_hex(&Sha256::digest(&bytes)),
        }));
    }

    let index = serde_json::to_vec_pretty(&serde_json::json!({ "profiles": entries }))?;
    let signature = signing.sign(&index);

    std::fs::write(out, &index).with_context(|| format!("writing {}", out.display()))?;
    let sig_path = PathBuf::from(format!("{}.sig", out.display()));
    std::fs::write(&sig_path, to_hex(&signature.to_bytes()))
        .with_context(|| format!("writing {}", sig_path.display()))?;

    println!(
        "signed {} profile(s)\n  {}\n  {}",
        entries.len(),
        out.display(),
        sig_path.display()
    );
    println!("serve both from {base}/ alongside the profile files.");
    Ok(())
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
