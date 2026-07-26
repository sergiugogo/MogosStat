//! Hard-rule guard: paths Mogo's Stat must never move or delete, under any
//! circumstance (docs/SAFETY.md rule 1). There is deliberately no way to
//! bypass this check; every cleanup operation calls it unconditionally.
//!
//! The checks err on the side of over-blocking: a segment match on
//! `\windows\system32\` also blocks a backup copy at `D:\backup\windows\
//! system32\`, which is an acceptable price for never touching the real one.
//!
//! Three properties matter as much as the list itself:
//!
//! * **Canonicalization first.** The guard resolves `..`, 8.3 short names
//!   (`C:\PROGRA~1`) and symlink/junction indirection before comparing, so
//!   `C:\Windows\System32\..\SysWOW64\x` cannot walk around a textual check.
//!   A path that exists but cannot be resolved is refused, not allowed.
//! * **Whole-segment comparison.** Matching is done on `\segment\`
//!   boundaries, so `\windows\system\` never matches `\windows\system32\`
//!   and `C:\MogosStatOther` is not "inside" `C:\MogosStat`.
//! * **Reparse points are never moved.** A junction inside an otherwise
//!   cleanable tree would let a rename redirect the operation at whatever it
//!   points to, and any check run against the target would not describe what
//!   the rename actually does.

use std::path::{Path, PathBuf};

/// `FILE_ATTRIBUTE_REPARSE_POINT`: symlink, junction, or another filter's
/// reparse tag (OneDrive placeholders, dedup stubs, ...).
pub const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// Path segments that must never be touched, on any drive. Written with
/// leading and trailing separators and compared against the canonical,
/// lowercased, `\`-separated form of the path (itself given a trailing
/// separator), so each entry matches whole segments only.
///
/// Broader than the four segments the first version carried: this guard is
/// the last line of defense behind classification, so it also covers the
/// locations a mis-scoped or hostile profile rule is most likely to reach.
const FORBIDDEN_SEGMENTS: &[(&str, &str)] = &[
    // Core Windows.
    (
        "\\windows\\system32\\",
        "core Windows system files (System32)",
    ),
    (
        "\\windows\\syswow64\\",
        "core Windows system files (SysWOW64)",
    ),
    ("\\windows\\system\\", "core Windows system files (System)"),
    (
        "\\windows\\winsxs\\",
        "the Windows component store (WinSxS)",
    ),
    ("\\windows\\boot\\", "Windows boot files"),
    ("\\windows\\servicing\\", "the Windows servicing stack"),
    ("\\windows\\fonts\\", "the Windows font store"),
    ("\\windows\\inf\\", "Windows driver INF files"),
    ("\\windows\\assembly\\", "the .NET global assembly cache"),
    (
        "\\windows\\microsoft.net\\",
        "the .NET Framework installation",
    ),
    // Installed programs and machine-wide vendor state.
    ("\\program files\\", "installed programs (Program Files)"),
    (
        "\\program files (x86)\\",
        "installed programs (Program Files (x86))",
    ),
    (
        "\\programdata\\microsoft\\",
        "machine-wide Microsoft state (ProgramData)",
    ),
    // Recovery and restore data.
    (
        "\\system volume information\\",
        "System Volume Information (restore points)",
    ),
    ("\\$recycle.bin\\", "the Recycle Bin"),
];

/// Segments forbidden only directly beneath a drive root, e.g. `C:\Boot\`.
/// Kept separate from [`FORBIDDEN_SEGMENTS`] so an ordinary project folder
/// named `boot` or `efi` further down a tree stays cleanable.
const FORBIDDEN_ROOT_SEGMENTS: &[(&str, &str)] = &[
    ("boot", "boot configuration data"),
    ("efi", "the EFI system partition"),
    ("recovery", "Windows recovery data"),
];

/// Whole file names that must never be moved, wherever they live. Registry
/// hives are the case SAFETY.md rule 1 calls out that no directory rule
/// covers: `NTUSER.DAT` sits in every user profile root.
const FORBIDDEN_FILE_NAMES: &[&str] = &[
    "ntuser.dat",
    "usrclass.dat",
    "pagefile.sys",
    "swapfile.sys",
    "hiberfil.sys",
    "bootmgr",
    "bcd",
];

/// Returns a human-readable reason when `path` must not be touched.
/// `protected_roots` adds runtime-known locations (the quarantine roots
/// themselves, so quarantined data can never be re-quarantined into a loop).
///
/// Fails closed: anything that exists but cannot be resolved or inspected is
/// refused rather than allowed.
pub fn forbidden_reason(path: &Path, protected_roots: &[PathBuf]) -> Option<String> {
    if path.parent().is_none() {
        return Some("drive roots cannot be cleaned".into());
    }

    // A reparse point must never be moved: renaming it carries the link
    // away, and a check performed on the target would not describe what the
    // rename actually does.
    if let Some(reason) = reparse_point_reason(path) {
        return Some(reason);
    }

    // Canonicalize before matching so `..`, 8.3 short names and junction
    // indirection cannot walk around the checks below.
    let canonical = canonicalize(path);
    let lower = match &canonical {
        Some(c) => {
            // `C:\Users\..` has a parent literally but resolves to a root.
            if c.parent().is_none() {
                return Some("drive roots cannot be cleaned".into());
            }
            normalize_for_check(c)
        }
        None if path.exists() => {
            return Some("path could not be resolved for the safety check".into());
        }
        // Does not exist: nothing to move anyway, but still run the textual
        // checks so the caller gets the accurate refusal reason.
        None => normalize_for_check(path),
    };

    if let Some(reason) = segment_reason(&lower) {
        return Some(reason);
    }

    if let Some(name) = lower.rsplit('\\').next() {
        if FORBIDDEN_FILE_NAMES.contains(&name) {
            return Some(format!("{name} is a protected system file"));
        }
    }

    // the Mogo's Stat installation directory.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(install_dir) = exe.parent() {
            if is_within(&lower, &normalized_root(install_dir)) {
                return Some("the Mogo's Stat installation directory".into());
            }
        }
    }

    // Compare the original path too: a quarantine root that does not exist
    // yet cannot be canonicalized.
    let raw = normalize_for_check(path);
    for root in protected_roots {
        let root_l = normalized_root(root);
        if is_within(&lower, &root_l) || is_within(&raw, &root_l) {
            return Some("inside a Mogo's Stat quarantine folder".into());
        }
    }

    None
}

/// Whole-segment match against both forbidden lists.
fn segment_reason(lower: &str) -> Option<String> {
    // Trailing separator so a path that *is* the forbidden directory (e.g.
    // `c:\program files`) matches the `\program files\` entry too.
    let hay = format!("{lower}\\");
    for (segment, what) in FORBIDDEN_SEGMENTS {
        if hay.contains(segment) {
            return Some(format!("{what} must never be touched"));
        }
    }
    // Root-anchored: `<drive>:\<segment>\...` only.
    let after_root = hay
        .strip_prefix(char::is_alphabetic)
        .and_then(|r| r.strip_prefix(":\\"));
    if let Some(rest) = after_root {
        if let Some(first) = rest.split('\\').next() {
            for (segment, what) in FORBIDDEN_ROOT_SEGMENTS {
                if first == *segment {
                    return Some(format!("{what} must never be touched"));
                }
            }
        }
    }
    None
}

/// `Some(reason)` when the path itself is a reparse point (symlink,
/// junction, or any other reparse tag). Never follows the link.
fn reparse_point_reason(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() {
        return Some("symlinks and junctions are never moved or deleted".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Some("reparse points are never moved or deleted".into());
        }
    }
    None
}

/// Canonicalize without leaving the `\\?\` verbatim prefix in place, so the
/// segment checks see ordinary `C:\...` paths.
fn canonicalize(path: &Path) -> Option<PathBuf> {
    let c = std::fs::canonicalize(path).ok()?;
    let s = c.to_string_lossy();
    Some(PathBuf::from(
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    ))
}

/// Canonical (or, failing that, textual) normalized form of a directory used
/// as a containment root.
fn normalized_root(dir: &Path) -> String {
    canonicalize(dir)
        .map(|c| normalize_for_check(&c))
        .unwrap_or_else(|| normalize_for_check(dir))
}

/// True when `path` is the directory `root` or something beneath it,
/// comparing whole segments.
fn is_within(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('\\');
    if root.is_empty() {
        return false;
    }
    path == root || path.starts_with(&format!("{root}\\"))
}

/// Lowercased, backslash-separated, trailing-separator-free form for the
/// checks above.
fn normalize_for_check(path: &Path) -> String {
    let mut s = path.to_string_lossy().to_lowercase().replace('/', "\\");
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_system_locations_on_any_drive() {
        for path in [
            r"C:\Windows\System32\drivers\etc\hosts",
            r"C:\WINDOWS\WinSxS\amd64_something",
            r"C:\Windows\SysWOW64\kernel32.dll",
            r"C:\Windows\Servicing\x",
            r"C:\Windows\Fonts\arial.ttf",
            r"C:\Windows\assembly\gac",
            r"C:\Windows\System\ole2.dll",
            r"D:\Windows\Boot\BCD",
            r"E:\System Volume Information\x",
            r"C:\Program Files\Defender\MsMpEng.exe",
            r"C:\Program Files (x86)\Thing\a.dll",
            r"C:\ProgramData\Microsoft\Windows\x",
            r"C:\$Recycle.Bin\S-1-5-21\x",
            r"C:\Recovery\WindowsRE\winre.wim",
            r"D:\EFI\Microsoft\Boot\bootmgfw.efi",
            r"d:/windows/system32/kernel32.dll",
        ] {
            assert!(
                forbidden_reason(Path::new(path), &[]).is_some(),
                "{path} must be forbidden"
            );
        }
    }

    /// The directory itself, not just its contents, is protected.
    #[test]
    fn blocks_the_forbidden_directories_themselves() {
        for path in [r"C:\Program Files", r"C:\Windows\System32", r"C:\Recovery"] {
            assert!(
                forbidden_reason(Path::new(path), &[]).is_some(),
                "{path} must be forbidden"
            );
        }
    }

    #[test]
    fn blocks_protected_file_names_anywhere() {
        for path in [
            r"C:\Users\someone\NTUSER.DAT",
            r"D:\backup\ntuser.dat",
            r"E:\pagefile.sys",
        ] {
            assert!(
                forbidden_reason(Path::new(path), &[]).is_some(),
                "{path} must be forbidden"
            );
        }
    }

    #[test]
    fn blocks_drive_roots_and_quarantine_roots() {
        assert!(forbidden_reason(Path::new(r"C:\"), &[]).is_some());
        let roots = vec![PathBuf::from(r"C:\MogosStat\Quarantine")];
        assert!(
            forbidden_reason(Path::new(r"C:\MogosStat\Quarantine\7\C\x.txt"), &roots).is_some()
        );
        // Whole-segment comparison: a sibling that merely shares a name
        // prefix is not inside the root.
        assert!(forbidden_reason(Path::new(r"C:\MogosStat\QuarantineOld\x"), &roots).is_none());
    }

    #[test]
    fn allows_ordinary_user_paths() {
        for path in [
            r"C:\Users\someone\AppData\Local\Temp\x.tmp",
            r"C:\Users\someone\AppData\Local\Google\Chrome\User Data\Default\Cache",
            r"D:\projects\thing\node_modules",
            // `boot` and `efi` are only protected at a drive root.
            r"D:\projects\myos\boot\loader.bin",
            r"D:\projects\thing\efi\x",
            // ProgramData outside the Microsoft subtree stays cleanable.
            r"C:\ProgramData\SomeApp\cache\x.bin",
        ] {
            assert!(
                forbidden_reason(Path::new(path), &[]).is_none(),
                "{path} must be allowed"
            );
        }
    }

    /// Regression: a textual guard alone is walked around by `..` and by 8.3
    /// short names. These only resolve when the path exists, so the test
    /// skips when the location is absent.
    #[cfg(windows)]
    #[test]
    fn traversal_cannot_reach_a_forbidden_location() {
        let sneaky = Path::new(r"C:\Windows\System32\..\SysWOW64\kernel32.dll");
        if sneaky.exists() {
            assert!(
                forbidden_reason(sneaky, &[]).is_some(),
                "traversal into SysWOW64 must be refused"
            );
        }
        let short = Path::new(r"C:\PROGRA~1");
        if short.exists() {
            assert!(
                forbidden_reason(short, &[]).is_some(),
                "8.3 short name for Program Files must be refused"
            );
        }
    }

    /// A junction placed inside a cleanable tree must be refused outright
    /// rather than renamed.
    #[cfg(windows)]
    #[test]
    fn reparse_points_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("real");
        std::fs::create_dir_all(&target).unwrap();
        let link = dir.path().join("link");

        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !made {
            return; // junction creation unavailable in this environment
        }
        let reason = forbidden_reason(&link, &[]).expect("junction must be refused");
        assert!(
            reason.contains("junction") || reason.contains("reparse"),
            "unexpected reason: {reason}"
        );
    }

    /// A path that has a parent literally but canonicalizes to a drive root
    /// must still be refused.
    #[cfg(windows)]
    #[test]
    fn traversal_to_a_drive_root_is_refused() {
        let up = Path::new(r"C:\Users\..");
        if up.exists() {
            assert_eq!(
                forbidden_reason(up, &[]).as_deref(),
                Some("drive roots cannot be cleaned")
            );
        }
    }
}
