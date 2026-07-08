pub mod types;
pub mod walker;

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
