//! Creating and validating a directory that untrusted local users must not
//! be able to read or tamper with.
//!
//! This exists because the quarantine root can live at a drive root
//! (`D:\MogosStat\Quarantine`), and the default DACL on a Windows volume
//! root is permissive in two ways that matter:
//!
//! ```text
//! BUILTIN\Users:(OI)(CI)(RX)                       <- read everything below
//! NT AUTHORITY\Authenticated Users:(OI)(CI)(IO)(M) <- MODIFY on every child
//! NT AUTHORITY\Authenticated Users:(AD)            <- create dirs at the root
//! ```
//!
//! Inheriting that would make quarantined data (browser caches, session
//! stores, anything the user cleaned) readable *and writable* by every
//! authenticated local user. Writable matters most: restore moves an item
//! back to its original path with the privileges of Mogo's Stat, so a tampered
//! quarantine file is a path to writing attacker content into the original
//! location.
//!
//! The third ACE also means a low-privilege user can pre-create
//! `D:\MogosStat` and own it before Mogo's Stat ever runs, which is why
//! [`ensure_secure_dir`] validates the owner of a directory it did not
//! create rather than trusting it.

use std::path::Path;

/// Why a directory could not be established as a safe location.
#[derive(Debug, Clone)]
pub struct InsecureDir {
    pub reason: String,
}

impl std::fmt::Display for InsecureDir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// Create `dir` (and its parents) such that only SYSTEM, the local
/// Administrators group and the current user may read or write it. If it
/// already exists, verify it is owned by one of those principals and
/// re-apply the DACL; refuse otherwise.
///
/// On non-Windows targets this only creates the directory: the crate's
/// cleanup engine is Windows-only in practice, and the tests run everywhere.
pub fn ensure_secure_dir(dir: &Path) -> Result<(), InsecureDir> {
    #[cfg(windows)]
    {
        windows_impl::ensure(dir)
    }
    #[cfg(not(windows))]
    {
        std::fs::create_dir_all(dir).map_err(|e| InsecureDir {
            reason: format!("cannot create {}: {e}", dir.display()),
        })
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::InsecureDir;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HANDLE, HLOCAL};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        GetNamedSecurityInfoW, SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        EqualSid, GetSecurityDescriptorDacl, GetTokenInformation, IsWellKnownSid, TokenUser,
        WinBuiltinAdministratorsSid, WinLocalSystemSid, ACL, DACL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        PSID, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// Owner-safe wrapper: frees a LocalAlloc'd buffer on drop.
    struct LocalBuf(*mut core::ffi::c_void);
    impl Drop for LocalBuf {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { LocalFree(self.0 as HLOCAL) };
            }
        }
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    fn err(reason: String) -> InsecureDir {
        InsecureDir { reason }
    }

    /// SID of the user the process runs as, as a heap buffer holding a
    /// `TOKEN_USER` whose `.User.Sid` points inside it.
    fn current_user_sid() -> Result<Vec<u8>, InsecureDir> {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(err("cannot open the process token".into()));
            }
            let mut needed = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
            if needed == 0 {
                return Err(err("cannot size the process token".into()));
            }
            let mut buf = vec![0u8; needed as usize];
            let ok = GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                needed,
                &mut needed,
            );
            if ok == 0 {
                return Err(err("cannot read the process token".into()));
            }
            Ok(buf)
        }
    }

    /// String SID (`S-1-5-21-...`) for use in an SDDL string.
    fn sid_to_string(sid: PSID) -> Result<String, InsecureDir> {
        unsafe {
            let mut out: *mut u16 = std::ptr::null_mut();
            if ConvertSidToStringSidW(sid, &mut out) == 0 {
                return Err(err("cannot format the current user SID".into()));
            }
            let _guard = LocalBuf(out as *mut core::ffi::c_void);
            let mut len = 0usize;
            while *out.add(len) != 0 {
                len += 1;
            }
            Ok(String::from_utf16_lossy(std::slice::from_raw_parts(
                out, len,
            )))
        }
    }

    /// `true` when the SID is SYSTEM, the built-in Administrators group, or
    /// the current user: the three principals allowed to own the quarantine.
    fn is_trusted_owner(owner: PSID, user_sid: PSID) -> bool {
        unsafe {
            if !owner.is_null() && EqualSid(owner, user_sid) != 0 {
                return true;
            }
            IsWellKnownSid(owner, WinLocalSystemSid) != 0
                || IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0
        }
    }

    /// Read the owner SID of an existing path and check it against the
    /// trusted set.
    fn owner_is_trusted(dir: &Path, user_sid: PSID) -> Result<bool, InsecureDir> {
        let name = wide(dir);
        unsafe {
            let mut owner: PSID = std::ptr::null_mut();
            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            let rc = GetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut sd,
            );
            if rc != ERROR_SUCCESS {
                return Err(err(format!(
                    "cannot read the owner of {} (error {rc})",
                    dir.display()
                )));
            }
            let _guard = LocalBuf(sd);
            Ok(is_trusted_owner(owner, user_sid))
        }
    }

    /// Build a protected DACL granting full control to SYSTEM,
    /// Administrators and the current user, and nothing to anyone else.
    /// `OICI` makes it inherit to everything created underneath.
    fn apply_dacl(dir: &Path, user_sid_string: &str) -> Result<(), InsecureDir> {
        let sddl = format!("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{user_sid_string})");
        let sddl_w: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let name = wide(dir);
        unsafe {
            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_w.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(err("cannot build the quarantine security descriptor".into()));
            }
            let _guard = LocalBuf(sd);

            // The descriptor SDDL builds for us is *self-relative*: its
            // `Dacl` field is a byte offset, not a pointer. Reading it as a
            // pointer faults, so extract the DACL through the accessor,
            // which understands both layouts.
            let mut present = 0i32;
            let mut defaulted = 0i32;
            let mut dacl: *mut ACL = std::ptr::null_mut();
            if GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) == 0
                || present == 0
            {
                return Err(err("cannot extract the quarantine DACL".into()));
            }

            let rc = SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            );
            if rc != ERROR_SUCCESS {
                return Err(err(format!(
                    "cannot secure {} (error {rc}); refusing to use it",
                    dir.display()
                )));
            }
        }
        Ok(())
    }

    pub fn ensure(dir: &Path) -> Result<(), InsecureDir> {
        let user_buf = current_user_sid()?;
        let user_sid = unsafe { (*(user_buf.as_ptr() as *const TOKEN_USER)).User.Sid };
        let user_sid_string = sid_to_string(user_sid)?;

        let existed = dir.exists();
        if !existed {
            std::fs::create_dir_all(dir).map_err(|e| {
                err(format!(
                    "cannot create the quarantine root {}: {e}",
                    dir.display()
                ))
            })?;
        } else if !owner_is_trusted(dir, user_sid)? {
            // Someone else created this directory first. On a volume root
            // any authenticated user can do that, so this is a real
            // squatting vector, not a theoretical one.
            return Err(err(format!(
                "{} is owned by another user; refusing to quarantine into it. \
                 Delete or take ownership of the folder and retry.",
                dir.display()
            )));
        }

        // Applied on every call, not just at creation: a directory created
        // by an older build inherited the volume-root ACEs and must be
        // repaired rather than trusted.
        apply_dacl(dir, &user_sid_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_the_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Quarantine");
        ensure_secure_dir(&dir).expect("should create");
        assert!(dir.is_dir());
        // Idempotent: a second call on our own directory is fine.
        ensure_secure_dir(&dir).expect("should re-secure");
    }

    /// The DACL must actually deny an unrelated principal. `icacls` is the
    /// simplest way to observe the resulting ACL from a test.
    #[cfg(windows)]
    #[test]
    fn applied_dacl_is_protected_and_excludes_users() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Quarantine");
        ensure_secure_dir(&dir).unwrap();

        let out = std::process::Command::new("icacls")
            .arg(&dir)
            .output()
            .expect("icacls should run");
        let acl = String::from_utf8_lossy(&out.stdout);
        assert!(
            !acl.contains("BUILTIN\\Users:") && !acl.contains("Authenticated Users:"),
            "quarantine DACL still grants broad access:\n{acl}"
        );
        assert!(
            acl.contains("NT AUTHORITY\\SYSTEM") && acl.contains("BUILTIN\\Administrators"),
            "quarantine DACL lost an administrative principal:\n{acl}"
        );
    }
}
