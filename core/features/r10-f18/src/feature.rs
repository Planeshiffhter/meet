//! Feature R10-F18: R08 Zero-Knowledge E2EE Sensitive Vault Mode.

use meet_auth_guard::{encrypt_aes256_gcm, SigningSecret};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const F18_AEAD_DOMAIN: &str = "meet.f18.zk_e2ee_vault.v1";
const F18_DEGRADED_MARKER: &str = "LOCKED_READONLY_DEGRADED";
const F18_MODE_ACTIVE: &str = "r08_zk_e2ee_sensitive_vault";
const F18_MODE_DEGRADED: &str = "ses2_locked_vault_readonly";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F18Input {
    pub vault_scope: String,
    pub client_key_commitment_sha256: String,
    pub sensitive_payload: String,
    pub allowed_subjects: Vec<String>,
    pub requesting_subject: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F18ZkVaultState {
    pub vault_scope: String,
    pub access_granted: bool,
    pub sealed_envelope_aes256_gcm: String,
    pub client_key_commitment_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

fn compute_state_checksum(
    tenant_id: &str,
    vault_scope: &str,
    access_granted: bool,
    sealed_envelope: &str,
    commitment: &str,
    execution_mode: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(tenant_id.as_bytes());
    hasher.update(b"|");
    hasher.update(vault_scope.as_bytes());
    hasher.update(b"|");
    hasher.update(if access_granted { b"1" } else { b"0" });
    hasher.update(b"|");
    hasher.update(sealed_envelope.as_bytes());
    hasher.update(b"|");
    hasher.update(commitment.as_bytes());
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    hex::encode(hasher.finalize())
}

/// Evaluates Feature R10-F18 zero-knowledge E2EE sensitive vault sealing with fail-closed
/// subject authorization and AES-256-GCM envelope encryption.
pub fn evaluate_f18_zk_vault(
    input: &F18Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F18ZkVaultState, String> {
    if input.vault_scope.trim().is_empty() {
        return Err("vault_scope must be non-empty".to_string());
    }
    if input.sensitive_payload.trim().is_empty() {
        return Err("sensitive_payload must be non-empty".to_string());
    }
    if input.requesting_subject.trim().is_empty() {
        return Err("requesting_subject must be non-empty".to_string());
    }
    if !is_valid_sha256_hex(&input.client_key_commitment_sha256) {
        return Err(
            "client_key_commitment_sha256 must be exactly 64 ASCII hex characters".to_string(),
        );
    }

    let authorized = input
        .allowed_subjects
        .iter()
        .any(|subject| subject == &input.requesting_subject);
    if !authorized {
        return Err("subject not authorized for zero-knowledge vault".to_string());
    }

    let aad = format!("{tenant_id}|{}", input.vault_scope);
    let (plaintext, execution_mode) = if degraded {
        (F18_DEGRADED_MARKER.as_bytes(), F18_MODE_DEGRADED)
    } else {
        (input.sensitive_payload.as_bytes(), F18_MODE_ACTIVE)
    };

    let sealed_envelope_aes256_gcm =
        encrypt_aes256_gcm(signing_secret, F18_AEAD_DOMAIN, aad.as_bytes(), plaintext)
            .map_err(|err| format!("failed to seal zero-knowledge vault envelope: {err}"))?;

    let access_granted = true;
    let state_checksum = compute_state_checksum(
        tenant_id,
        &input.vault_scope,
        access_granted,
        &sealed_envelope_aes256_gcm,
        &input.client_key_commitment_sha256,
        execution_mode,
    );

    Ok(F18ZkVaultState {
        vault_scope: input.vault_scope.clone(),
        access_granted,
        sealed_envelope_aes256_gcm,
        client_key_commitment_sha256: input.client_key_commitment_sha256.clone(),
        execution_mode: execution_mode.to_string(),
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use meet_auth_guard::decrypt_aes256_gcm;

    const TEST_COMMITMENT: &str =
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn test_secret() -> SigningSecret {
        SigningSecret::new("k9f2a8b4c7d1e3f5a0b2c4d6e8f0a1b3c5d7e9f1a3b5c7d9")
            .expect("valid signing secret")
    }

    fn base_input() -> F18Input {
        F18Input {
            vault_scope: "board/executive-q4".to_string(),
            client_key_commitment_sha256: TEST_COMMITMENT.to_string(),
            sensitive_payload: "confidential-merger-notes".to_string(),
            allowed_subjects: vec!["user:alice".to_string(), "user:bob".to_string()],
            requesting_subject: "user:alice".to_string(),
        }
    }

    #[test]
    fn seals_and_roundtrips_aes256_gcm_envelope() {
        let secret = test_secret();
        let input = base_input();
        let state = evaluate_f18_zk_vault(&input, "tenant-alpha", &secret, false)
            .expect("authorized evaluation succeeds");

        assert!(state.access_granted);
        assert_eq!(state.vault_scope, input.vault_scope);
        assert_eq!(state.execution_mode, "r08_zk_e2ee_sensitive_vault");
        assert_eq!(state.client_key_commitment_sha256, TEST_COMMITMENT);
        assert_eq!(state.state_checksum.len(), 64);

        let aad = b"tenant-alpha|board/executive-q4";
        let plaintext = decrypt_aes256_gcm(
            &secret,
            F18_AEAD_DOMAIN,
            aad,
            &state.sealed_envelope_aes256_gcm,
        )
        .expect("decrypt sealed envelope");
        assert_eq!(plaintext, b"confidential-merger-notes");

        assert!(decrypt_aes256_gcm(
            &secret,
            F18_AEAD_DOMAIN,
            b"tenant-beta|board/executive-q4",
            &state.sealed_envelope_aes256_gcm,
        )
        .is_err());
    }

    #[test]
    fn rejects_invalid_key_commitment_and_unauthorized_subject() {
        let secret = test_secret();

        let mut bad_commitment = base_input();
        bad_commitment.client_key_commitment_sha256 = "not-a-sha256-digest".to_string();
        assert!(evaluate_f18_zk_vault(&bad_commitment, "tenant-alpha", &secret, false).is_err());

        let mut unauthorized = base_input();
        unauthorized.requesting_subject = "user:mallory".to_string();
        let err = evaluate_f18_zk_vault(&unauthorized, "tenant-alpha", &secret, false)
            .expect_err("unauthorized subject must fail closed");
        assert_eq!(err, "subject not authorized for zero-knowledge vault");
    }

    #[test]
    fn degraded_mode_seals_locked_readonly_marker() {
        let secret = test_secret();
        let input = base_input();
        let state = evaluate_f18_zk_vault(&input, "tenant-alpha", &secret, true)
            .expect("degraded evaluation succeeds");

        assert!(state.access_granted);
        assert_eq!(state.execution_mode, "ses2_locked_vault_readonly");
        assert_eq!(state.state_checksum.len(), 64);

        let plaintext = decrypt_aes256_gcm(
            &secret,
            F18_AEAD_DOMAIN,
            b"tenant-alpha|board/executive-q4",
            &state.sealed_envelope_aes256_gcm,
        )
        .expect("decrypt degraded marker");
        assert_eq!(plaintext, b"LOCKED_READONLY_DEGRADED");
    }
}
