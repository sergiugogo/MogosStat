#[cfg(windows)]
pub mod mft;
pub mod types;
pub mod walker;

use std::path::Path;

use types::{ScanProgress, ScanResult};
use walker::ScanOptions;

/// Scan with the fastest available strategy: the MFT reader for drive roots
/// when the process can open the raw volume (elevated + NTFS), the parallel
/// walker otherwise. The fallback is silent by design; both paths produce
/// the same `ScanResult` shape.
#[cfg(windows)]
pub fn scan_auto<P: AsRef<Path>>(
    root: P,
    opts: &ScanOptions,
    mut on_progress: impl FnMut(&ScanProgress),
) -> Result<ScanResult, types::ScanError> {
    if !opts.disable_mft {
        if let Some(drive) = mft::drive_root_of(root.as_ref()) {
            match mft::scan_mft(&drive, &mut on_progress) {
                Ok(result) => return Ok(result),
                Err(e) => eprintln!("MFT scan unavailable ({e}); using the directory walker"),
            }
        }
    }
    walker::scan(root, opts, on_progress)
}

#[cfg(not(windows))]
pub fn scan_auto<P: AsRef<Path>>(
    root: P,
    opts: &ScanOptions,
    on_progress: impl FnMut(&ScanProgress),
) -> Result<ScanResult, types::ScanError> {
    walker::scan(root, opts, on_progress)
}

/// Whether NTFS actually updates last-access timestamps on this machine.
///
/// Windows disables or lazily updates last-access time on many systems
/// (`NtfsDisableLastAccessUpdate`), in which case age analysis based on
/// access times would flag everything as ancient. Callers should fall back
/// to modified times when this returns false. The registry value uses bit 0
/// for the on/off state (0/2 = enabled, 1/3 = disabled).
#[cfg(windows)]
pub fn last_access_times_reliable() -> bool {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;

    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\FileSystem")
        .and_then(|key| key.get_value::<u32, _>("NtfsDisableLastAccessUpdate"))
        .map(|value| value & 1 == 0)
        .unwrap_or(true)
}

#[cfg(not(windows))]
pub fn last_access_times_reliable() -> bool {
    true
}
