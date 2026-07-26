//! End-to-end check that what the signing tool produces is what the app
//! accepts. The two halves live in different crates (`mogos-stat-cli` signs,
//! `mogos-stat-core` verifies), so a format drift between them would
//! otherwise only surface in production, on the one code path whose whole
//! job is to refuse tampered input.

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

use mogos_stat_core::profiles::update::{
    safe_profile_name, verify_index_with, verify_profile_bytes, UpdateError,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Mirrors `mogostat sign-index`: same JSON shape, same hash encoding,
/// same detached-signature-over-exact-bytes rule.
fn sign_index(signing: &SigningKey, files: &[(&str, &[u8])]) -> (Vec<u8>, String) {
    let entries: Vec<serde_json::Value> = files
        .iter()
        .map(|(name, body)| {
            serde_json::json!({
                "name": name,
                "url": format!("https://profiles.example.com/{name}"),
                "sha256": hex(&Sha256::digest(body)),
            })
        })
        .collect();
    let index = serde_json::to_vec_pretty(&serde_json::json!({ "profiles": entries })).unwrap();
    let signature = hex(&signing.sign(&index).to_bytes());
    (index, signature)
}

#[test]
fn a_signed_index_round_trips_and_its_files_verify() {
    let signing = SigningKey::from_bytes(&[42u8; 32]);
    let key = signing.verifying_key();

    let chrome = b"app: { name: Chrome, id: google-chrome }\npaths: []\n".as_slice();
    let vscode = b"app: { name: VS Code, id: vscode }\npaths: []\n".as_slice();
    let (index_bytes, signature) = sign_index(
        &signing,
        &[("chrome.yaml", chrome), ("vscode.yaml", vscode)],
    );

    let index = verify_index_with(&key, &index_bytes, &signature).expect("index must verify");
    assert_eq!(index.profiles.len(), 2);

    // Every listed file verifies against the hash the signed index carries.
    for (entry, body) in index.profiles.iter().zip([chrome, vscode]) {
        safe_profile_name(&entry.name).expect("name must be a plain component");
        verify_profile_bytes(entry, body).expect("body must match the signed hash");
    }

    // Swapping one file's contents while keeping the signed index is the
    // exact attack the per-file hash exists to stop.
    let swapped =
        b"app: { name: Chrome, id: google-chrome }\npaths:\n  - pattern: '%USERPROFILE%/**'\n";
    assert!(matches!(
        verify_profile_bytes(&index.profiles[0], swapped),
        Err(UpdateError::HashMismatch { .. })
    ));
}

/// The signature covers the index bytes exactly, so even a semantically
/// identical re-serialization does not verify. This is deliberate: it means
/// there is no canonicalization step for the two sides to disagree about.
#[test]
fn reserialized_index_does_not_verify() {
    let signing = SigningKey::from_bytes(&[11u8; 32]);
    let key = signing.verifying_key();
    let body = b"app: { name: X, id: x }\n".as_slice();
    let (index_bytes, signature) = sign_index(&signing, &[("x.yaml", body)]);

    let value: serde_json::Value = serde_json::from_slice(&index_bytes).unwrap();
    let compact = serde_json::to_vec(&value).unwrap();
    assert_ne!(compact, index_bytes, "compact form should differ");

    assert!(matches!(
        verify_index_with(&key, &compact, &signature),
        Err(UpdateError::BadSignature)
    ));
}
