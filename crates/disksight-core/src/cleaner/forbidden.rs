//! Hard-rule guard: paths DiskSight must never move or delete, under any
//! circumstance (docs/SAFETY.md rule 1). There is deliberately no way to
//! bypass this check; every cleanup operation calls it unconditionally.
//!
//! The checks err on the side of over-blocking: a substring match on
//! `\windows\system32\` also blocks a backup copy at `D:\backup\windows\
//! system32\`, which is an acceptable price for never touching the real one.

use std::path::{Path, PathBuf};

/// Returns a human-readable reason when `path` must not be touched.
/// `protected_roots` adds runtime-known locations (the quarantine roots
/// themselves, so quarantined data can never be re-quarantined into a loop).
pub fn forbidden_reason(path: &Path, protected_roots: &[PathBuf]) -> Option<String> {
    let lower = normalize_for_check(path);

    if path.parent().is_none() {
        return Some("drive roots cannot be cleaned".into());
    }

    const FORBIDDEN_SEGMENTS: [(&str, &str); 4] = [
        (
            "\\windows\\system32",
            "core Windows system files (System32)",
        ),
        ("\\windows\\winsxs", "the Windows component store (WinSxS)"),
        ("\\windows\\boot", "Windows boot files"),
        (
            "\\system volume information",
            "System Volume Information (restore points)",
        ),
    ];
    for (segment, what) in FORBIDDEN_SEGMENTS {
        if lower.contains(segment) {
            return Some(format!("{what} must never be touched"));
        }
    }

    // DiskSight's own installation directory.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(install_dir) = exe.parent() {
            let install = normalize_for_check(install_dir);
            if lower.starts_with(&install) {
                return Some("DiskSight's own installation directory".into());
            }
        }
    }

    for root in protected_roots {
        let root_l = normalize_for_check(root);
        if lower.starts_with(&root_l) {
            return Some("inside a DiskSight quarantine folder".into());
        }
    }

    None
}

/// Lowercased, backslash-separated, trailing-separator-free form for the
/// substring/prefix checks above.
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
            r"D:\Windows\Boot\BCD",
            r"E:\System Volume Information\x",
            r"d:/windows/system32/kernel32.dll",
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
        let roots = vec![PathBuf::from(r"C:\DiskSight\Quarantine")];
        assert!(
            forbidden_reason(Path::new(r"C:\DiskSight\Quarantine\7\C\x.txt"), &roots).is_some()
        );
    }

    #[test]
    fn allows_ordinary_user_paths() {
        for path in [
            r"C:\Users\someone\AppData\Local\Temp\x.tmp",
            r"C:\Users\someone\AppData\Local\Google\Chrome\User Data\Default\Cache",
            r"D:\projects\thing\node_modules",
        ] {
            assert!(
                forbidden_reason(Path::new(path), &[]).is_none(),
                "{path} must be allowed"
            );
        }
    }
}
