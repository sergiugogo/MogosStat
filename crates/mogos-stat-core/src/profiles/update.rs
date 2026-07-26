//! Integrity rules for downloaded app profiles.
//!
//! A profile is not passive data: it decides which paths are classified
//! `safe`, and the UI offers every `safe` path for one-click cleaning. A
//! profile set that an attacker can choose is therefore a deletion policy an
//! attacker can choose. Parsing and compiling a downloaded set (which is all
//! the first version checked) proves it is well formed, not that it came
//! from anyone in particular.
//!
//! So the update path enforces, in order:
//!
//! 1. **HTTPS only.** No `http://`, no `file://`, no scheme-relative URLs.
//! 2. **A signature over the index**, verified with a build-time Ed25519
//!    public key. The signature covers the exact index bytes, so there is no
//!    canonicalization step to disagree about.
//! 3. **A SHA-256 per profile**, listed in the (now trusted) index and
//!    checked against the downloaded bytes.
//! 4. **A strict file name**, resolved as a single path component, so
//!    nothing can be written outside the override directory.
//!
//! Builds without a configured key refuse to update at all rather than
//! falling back to unverified downloads.

use std::path::Path;

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// Hex-encoded Ed25519 public key (32 bytes, 64 hex chars) that profile
/// index signatures must verify against. Injected at build time:
///
/// ```text
/// MOGOSTAT_PROFILE_PUBKEY=<64 hex chars> cargo build --release
/// ```
///
/// Absent or malformed means "this build cannot install profile updates",
/// which is the safe failure: the embedded profile set still works.
const TRUSTED_PUBLIC_KEY: Option<&str> = option_env!("MOGOSTAT_PROFILE_PUBKEY");

/// Guard against a hostile index exhausting memory or disk.
const MAX_PROFILES: usize = 200;
const MAX_PROFILE_BYTES: usize = 1024 * 1024;
const MAX_INDEX_BYTES: usize = 512 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("profile updates are not available in this build: no signing key was configured")]
    NoTrustedKey,
    #[error("the update key configured for this build is invalid")]
    BadTrustedKey,
    #[error("profile updates must use https; refusing '{0}'")]
    NotHttps(String),
    #[error("the profile index signature is malformed")]
    MalformedSignature,
    #[error("the profile index is not signed by the Mogo's Stat profile key")]
    BadSignature,
    #[error("the profile index is not valid JSON: {0}")]
    MalformedIndex(String),
    #[error("the profile index lists {0} profiles; refusing more than {MAX_PROFILES}")]
    TooManyProfiles(usize),
    #[error("{0} is {1} bytes; refusing more than {MAX_PROFILE_BYTES}")]
    ProfileTooLarge(String, usize),
    #[error("the profile index is {0} bytes; refusing more than {MAX_INDEX_BYTES}")]
    IndexTooLarge(usize),
    #[error("refusing suspicious profile name '{0}'")]
    UnsafeName(String),
    #[error("'{name}' does not match the hash in the signed index (expected {expected})")]
    HashMismatch { name: String, expected: String },
    #[error("'{0}' has a malformed sha256 entry in the index")]
    MalformedHash(String),
}

/// One entry of the signed index.
#[derive(Debug, Clone, Deserialize)]
pub struct IndexEntry {
    pub name: String,
    pub url: String,
    /// Lowercase hex SHA-256 of the profile file's exact bytes.
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileIndex {
    pub profiles: Vec<IndexEntry>,
}

/// Reject anything that is not an `https://` URL. Checked for the index and
/// for every per-profile URL the index names, since the index only becomes
/// trusted after its signature verifies but its contents are still fetched
/// over the network afterwards.
pub fn require_https(url: &str) -> Result<(), UpdateError> {
    let trimmed = url.trim();
    if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://") {
        Ok(())
    } else {
        Err(UpdateError::NotHttps(url.to_string()))
    }
}

/// The build's trusted verifying key, if one was configured.
pub fn trusted_key() -> Result<VerifyingKey, UpdateError> {
    let hex = TRUSTED_PUBLIC_KEY
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or(UpdateError::NoTrustedKey)?;
    let bytes: [u8; 32] = decode_hex(hex)
        .and_then(|v| v.try_into().ok())
        .ok_or(UpdateError::BadTrustedKey)?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| UpdateError::BadTrustedKey)
}

/// True when this build can install profile updates at all. Lets the UI say
/// so up front instead of failing at the end of a download.
pub fn updates_available() -> bool {
    trusted_key().is_ok()
}

/// Verify `signature_hex` over the exact `index_bytes` using this build's
/// configured key, then parse them.
pub fn verify_index(index_bytes: &[u8], signature_hex: &str) -> Result<ProfileIndex, UpdateError> {
    verify_index_with(&trusted_key()?, index_bytes, signature_hex)
}

/// [`verify_index`] against an explicit key. Separated so tests (and the
/// signing tool) can exercise the real verification path without depending
/// on what the running build was compiled with.
///
/// Parsing happens only after the signature checks out, so serde never sees
/// unattributed bytes.
pub fn verify_index_with(
    key: &VerifyingKey,
    index_bytes: &[u8],
    signature_hex: &str,
) -> Result<ProfileIndex, UpdateError> {
    if index_bytes.len() > MAX_INDEX_BYTES {
        return Err(UpdateError::IndexTooLarge(index_bytes.len()));
    }
    let sig_bytes: [u8; 64] = decode_hex(signature_hex.trim())
        .and_then(|v| v.try_into().ok())
        .ok_or(UpdateError::MalformedSignature)?;
    let signature = Signature::from_bytes(&sig_bytes);
    // verify_strict rejects small-order public keys and non-canonical
    // encodings that plain `verify` would accept.
    key.verify_strict(index_bytes, &signature)
        .map_err(|_| UpdateError::BadSignature)?;

    let index: ProfileIndex = serde_json::from_slice(index_bytes)
        .map_err(|e| UpdateError::MalformedIndex(e.to_string()))?;
    if index.profiles.len() > MAX_PROFILES {
        return Err(UpdateError::TooManyProfiles(index.profiles.len()));
    }
    for entry in &index.profiles {
        safe_profile_name(&entry.name)?;
        require_https(&entry.url)?;
        if decode_hex(&entry.sha256).map(|h| h.len()) != Some(32) {
            return Err(UpdateError::MalformedHash(entry.name.clone()));
        }
    }
    Ok(index)
}

/// Confirm downloaded bytes match the hash the signed index committed to.
pub fn verify_profile_bytes(entry: &IndexEntry, bytes: &[u8]) -> Result<(), UpdateError> {
    if bytes.len() > MAX_PROFILE_BYTES {
        return Err(UpdateError::ProfileTooLarge(
            entry.name.clone(),
            bytes.len(),
        ));
    }
    let digest = Sha256::digest(bytes);
    let expected =
        decode_hex(&entry.sha256).ok_or_else(|| UpdateError::MalformedHash(entry.name.clone()))?;
    // Length-checked in verify_index; compare in constant time anyway so a
    // mismatch cannot be probed byte by byte.
    if digest.len() != expected.len() || !constant_time_eq(&digest, &expected) {
        return Err(UpdateError::HashMismatch {
            name: entry.name.clone(),
            expected: entry.sha256.clone(),
        });
    }
    Ok(())
}

/// Resolve a profile name to the single file component it must be.
///
/// The first version checked for `/`, `\` and `..` in the lowercased name.
/// That misses Windows drive-relative names: `C:evil.yaml` contains none of
/// them, and `Path::join` drops the base entirely for a prefixed-but-rootless
/// path, so the write lands relative to the process working directory
/// instead of the override folder. Resolving through `components()` and
/// demanding exactly one `Normal` part rejects that by construction.
pub fn safe_profile_name(name: &str) -> Result<&str, UpdateError> {
    let unsafe_name = || UpdateError::UnsafeName(name.to_string());
    if name.is_empty() || name.len() > 128 {
        return Err(unsafe_name());
    }
    if !name.to_ascii_lowercase().ends_with(".yaml") {
        return Err(unsafe_name());
    }
    // Reject anything a filesystem or shell might reinterpret, including
    // alternate data streams (`a.yaml:evil`) and wildcards.
    if name
        .chars()
        .any(|c| c.is_control() || r#":*?"<>|/\"#.contains(c))
    {
        return Err(unsafe_name());
    }
    let mut components = Path::new(name).components();
    let single = match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(c)), None) => c,
        _ => return Err(unsafe_name()),
    };
    if single.to_str() != Some(name) {
        return Err(unsafe_name());
    }
    Ok(name)
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_is_accepted() {
        assert!(require_https("https://example.com/index.json").is_ok());
        assert!(require_https("HTTPS://example.com/i.json").is_ok());
        for bad in [
            "http://example.com/index.json",
            "file:///C:/evil/index.json",
            "//example.com/index.json",
            "ftp://example.com/i.json",
            " http://example.com",
            "https:/example.com",
        ] {
            assert!(require_https(bad).is_err(), "{bad} must be refused");
        }
    }

    /// Regression for the drive-relative bypass: none of these may be
    /// accepted, and `C:evil.yaml` in particular escaped the original
    /// separator/`..` check.
    #[test]
    fn profile_names_must_be_a_single_plain_component() {
        assert_eq!(safe_profile_name("chrome.yaml").unwrap(), "chrome.yaml");
        assert_eq!(safe_profile_name("Chrome.YAML").unwrap(), "Chrome.YAML");
        for bad in [
            r"C:evil.yaml",
            r"C:\Windows\evil.yaml",
            "../evil.yaml",
            r"..\evil.yaml",
            "sub/evil.yaml",
            r"sub\evil.yaml",
            r"\\attacker\share\p.yaml",
            "a.yaml:stream.yaml",
            "*.yaml",
            "evil.exe",
            "evil.yaml.exe",
            "",
            ".yaml.",
        ] {
            assert!(
                safe_profile_name(bad).is_err(),
                "{bad:?} must be refused as a profile name"
            );
        }
    }

    #[test]
    fn hex_decoding_rejects_malformed_input() {
        assert_eq!(decode_hex("00ff"), Some(vec![0, 255]));
        assert_eq!(decode_hex("0"), None);
        assert_eq!(decode_hex("zz"), None);
        assert_eq!(decode_hex("00f"), None);
    }

    /// Without a build-time key the update path must refuse outright rather
    /// than accepting unverified profiles. This is the state of a default
    /// `cargo build`, so the assertion documents the shipped default.
    #[test]
    fn builds_without_a_key_refuse_to_update() {
        if TRUSTED_PUBLIC_KEY.map(str::trim).unwrap_or("").is_empty() {
            assert!(!updates_available());
            assert!(matches!(
                verify_index(b"{}", &"00".repeat(64)),
                Err(UpdateError::NoTrustedKey)
            ));
        }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Full round trip through the real verification path, covering the
    /// accept case, post-signing tampering, and a wrong signer.
    #[test]
    fn signed_index_verifies_and_tampering_is_caught() {
        use ed25519_dalek::{Signer, SigningKey};

        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let key = signing.verifying_key();
        let index = br#"{"profiles":[{"name":"chrome.yaml","url":"https://example.com/chrome.yaml","sha256":"0000000000000000000000000000000000000000000000000000000000000000"}]}"#;
        let sig = hex(&signing.sign(index).to_bytes());

        let parsed = verify_index_with(&key, index, &sig).expect("valid index must verify");
        assert_eq!(parsed.profiles.len(), 1);
        assert_eq!(parsed.profiles[0].name, "chrome.yaml");

        // A single flipped byte in the index invalidates the signature.
        let tampered = String::from_utf8(index.to_vec())
            .unwrap()
            .replace("chrome.yaml", "chrome.yam1");
        assert!(matches!(
            verify_index_with(&key, tampered.as_bytes(), &sig),
            Err(UpdateError::BadSignature)
        ));

        // A correctly-formed signature from a different key is refused.
        let attacker = SigningKey::from_bytes(&[9u8; 32]);
        let forged = hex(&attacker.sign(index).to_bytes());
        assert!(matches!(
            verify_index_with(&key, index, &forged),
            Err(UpdateError::BadSignature)
        ));
    }

    /// A signed index may still not name a file outside the override
    /// directory, nor point at a plaintext URL. Signature validity does not
    /// exempt the contents from the structural rules.
    #[test]
    fn a_signed_index_still_obeys_name_and_scheme_rules() {
        use ed25519_dalek::{Signer, SigningKey};

        let signing = SigningKey::from_bytes(&[3u8; 32]);
        let key = signing.verifying_key();
        let zero = "0".repeat(64);

        for (name, url, expect_name_error) in [
            ("C:evil.yaml", "https://example.com/e.yaml", true),
            ("../evil.yaml", "https://example.com/e.yaml", true),
            ("ok.yaml", "http://example.com/ok.yaml", false),
        ] {
            let index =
                format!(r#"{{"profiles":[{{"name":"{name}","url":"{url}","sha256":"{zero}"}}]}}"#);
            let sig = hex(&signing.sign(index.as_bytes()).to_bytes());
            let result = verify_index_with(&key, index.as_bytes(), &sig);
            if expect_name_error {
                assert!(
                    matches!(result, Err(UpdateError::UnsafeName(_))),
                    "{name} must be refused even when signed"
                );
            } else {
                assert!(
                    matches!(result, Err(UpdateError::NotHttps(_))),
                    "{url} must be refused even when signed"
                );
            }
        }
    }

    #[test]
    fn profile_bytes_must_match_the_signed_hash() {
        let body = b"app: { name: X, id: x }\n";
        let digest = format!("{:x}", Sha256::digest(body));
        let entry = IndexEntry {
            name: "x.yaml".into(),
            url: "https://example.com/x.yaml".into(),
            sha256: digest,
        };
        assert!(verify_profile_bytes(&entry, body).is_ok());
        assert!(matches!(
            verify_profile_bytes(&entry, b"app: { name: Y, id: y }\n"),
            Err(UpdateError::HashMismatch { .. })
        ));
    }
}
