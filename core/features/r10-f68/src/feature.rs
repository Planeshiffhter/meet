//! Feature R10-F68 — Biometric Voiceprint Privacy Kill-Switch.
//!
//! Enforces fail-closed validation on ephemeral key wrapping and BIPA/GDPR
//! compliance before executing cryptographic shredding of biometric voiceprints.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const PURGE_SLA_MAX_MS: u32 = 5000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F68Input {
    pub ephemeral_key_wrap: bool,
    pub bipa_gdpr_compliant: bool,
    pub crypto_shred_requested: bool,
    pub voiceprints_targeted: u32,
    pub purge_duration_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F68KillSwitchState {
    pub crypto_shredded: bool,
    pub purge_pct: f64,
    pub purge_sla_met: bool,
    pub shred_audit_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn sha256_hex(payload: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn evaluate_f68_voiceprint_killswitch(
    input: &F68Input,
    degraded: bool,
) -> Result<F68KillSwitchState, String> {
    if !input.ephemeral_key_wrap {
        return Err("ephemeral_key_wrap must be true to prevent backup leaks".to_string());
    }
    if !input.bipa_gdpr_compliant {
        return Err("bipa_gdpr_compliant must be true".to_string());
    }
    if input.voiceprints_targeted < 1 {
        return Err("voiceprints_targeted must be at least 1".to_string());
    }

    let crypto_shredded = input.crypto_shred_requested;
    let purge_pct = if crypto_shredded { 100.0 } else { 0.0 };
    let purge_sla_met = crypto_shredded && input.purge_duration_ms < PURGE_SLA_MAX_MS;
    let execution_mode = if degraded {
        "ses2_local_vault_immediate_key_wipe".to_string()
    } else {
        "r08_ephemeral_key_wrap_crypto_shred".to_string()
    };

    let audit_payload = format!(
        "f68_audit|ephemeral_key_wrap={}|bipa_gdpr_compliant={}|crypto_shred_requested={}|voiceprints_targeted={}|purge_duration_ms={}|execution_mode={}",
        input.ephemeral_key_wrap,
        input.bipa_gdpr_compliant,
        input.crypto_shred_requested,
        input.voiceprints_targeted,
        input.purge_duration_ms,
        execution_mode
    );
    let shred_audit_digest_sha256 = sha256_hex(&audit_payload);

    let checksum_payload = format!(
        "f68_state|crypto_shredded={crypto_shredded}|purge_pct={purge_pct:.2}|purge_sla_met={purge_sla_met}|shred_audit_digest_sha256={shred_audit_digest_sha256}|execution_mode={execution_mode}"
    );
    let state_checksum = sha256_hex(&checksum_payload);

    Ok(F68KillSwitchState {
        crypto_shredded,
        purge_pct,
        purge_sla_met,
        shred_audit_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypto_shred_under_5000ms_meets_full_purge_sla() {
        let input = F68Input {
            ephemeral_key_wrap: true,
            bipa_gdpr_compliant: true,
            crypto_shred_requested: true,
            voiceprints_targeted: 3,
            purge_duration_ms: 1200,
        };

        let state = evaluate_f68_voiceprint_killswitch(&input, false).expect("valid kill-switch");
        assert!(state.crypto_shredded);
        assert!((state.purge_pct - 100.0).abs() < f64::EPSILON);
        assert!(state.purge_sla_met);
        assert_eq!(state.execution_mode, "r08_ephemeral_key_wrap_crypto_shred");
        assert_eq!(state.shred_audit_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_disabled_ephemeral_key_wrap() {
        let input = F68Input {
            ephemeral_key_wrap: false,
            bipa_gdpr_compliant: true,
            crypto_shred_requested: true,
            voiceprints_targeted: 2,
            purge_duration_ms: 800,
        };

        let err = evaluate_f68_voiceprint_killswitch(&input, false).unwrap_err();
        assert!(err.contains("ephemeral_key_wrap"));
    }

    #[test]
    fn rejects_non_bipa_gdpr_compliant_input() {
        let input = F68Input {
            ephemeral_key_wrap: true,
            bipa_gdpr_compliant: false,
            crypto_shred_requested: true,
            voiceprints_targeted: 1,
            purge_duration_ms: 450,
        };

        let err = evaluate_f68_voiceprint_killswitch(&input, true).unwrap_err();
        assert!(err.contains("bipa_gdpr_compliant"));
    }
}
