use meet_auth_guard::{encrypt_aes256_gcm, SigningSecret};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F42Input {
    pub speaker_label: String,
    pub consent_opt_in: bool,
    pub embedding_vector: Vec<f32>,
    pub der_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F42VoiceprintState {
    pub speaker_label: String,
    pub embedding_dims: usize,
    pub der_sla_met: bool,
    pub encrypted_embedding_hex: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f42_voiceprint(
    input: &F42Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F42VoiceprintState, String> {
    if !input.consent_opt_in {
        return Err("voiceprint enrollment requires explicit consent_opt_in=true".to_string());
    }

    let label = input.speaker_label.trim();
    if label.is_empty() {
        return Err("speaker_label must not be empty".to_string());
    }

    if input.embedding_vector.len() < 8 {
        return Err("embedding_vector must contain at least 8 dimensions".to_string());
    }

    if !input.embedding_vector.iter().all(|v| v.is_finite()) {
        return Err("embedding_vector values must all be finite floats".to_string());
    }

    if !input.der_percent.is_finite() || !(0.0..=100.0).contains(&input.der_percent) {
        return Err("der_percent must be a finite value within 0.0..=100.0".to_string());
    }

    let plaintext = serde_json::to_vec(&input.embedding_vector).map_err(|e| e.to_string())?;
    let aad = format!("f42:{tenant_id}:{label}");
    let encrypted_b64 =
        encrypt_aes256_gcm(signing_secret, "f42_voiceprint", aad.as_bytes(), &plaintext)
            .map_err(|e| e.to_string())?;
    let encrypted_embedding_hex = hex::encode(encrypted_b64.as_bytes());

    let embedding_dims = input.embedding_vector.len();
    let der_sla_met = !degraded && input.der_percent < 6.0;
    let execution_mode = if degraded {
        "ses2_anonymous_speaker_clustering"
    } else {
        "onnx_ecapa_tdnn_e2ee_named"
    };

    let checksum_input = format!("f42|{tenant_id}|{label}|{embedding_dims}|{execution_mode}");
    let mut hasher = Sha256::new();
    hasher.update(checksum_input.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F42VoiceprintState {
        speaker_label: label.to_string(),
        embedding_dims,
        der_sla_met,
        encrypted_embedding_hex,
        execution_mode: execution_mode.to_string(),
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_secret() -> SigningSecret {
        SigningSecret::new("k9xP2mQ7vR4wN8tL1yB6jF3hD5cG0zA2sE9uW4iO7p")
            .expect("valid test signing secret")
    }

    #[test]
    fn valid_consented_voiceprint_encrypts_and_meets_der_sla() {
        let secret = test_secret();
        let input = F42Input {
            speaker_label: "  Alice Speaker  ".to_string(),
            consent_opt_in: true,
            embedding_vector: vec![0.1, -0.2, 0.3, -0.4, 0.5, -0.6, 0.7, -0.8],
            der_percent: 4.5,
        };

        let state = evaluate_f42_voiceprint(&input, "tenant-alpha", &secret, false)
            .expect("consented voiceprint should succeed");

        assert_eq!(state.speaker_label, "Alice Speaker");
        assert_eq!(state.embedding_dims, 8);
        assert!(state.der_sla_met);
        assert_eq!(state.execution_mode, "onnx_ecapa_tdnn_e2ee_named");
        assert!(!state.encrypted_embedding_hex.is_empty());
        assert!(hex::decode(&state.encrypted_embedding_hex).is_ok());
        assert_eq!(state.state_checksum.len(), 64);

        let state_again = evaluate_f42_voiceprint(&input, "tenant-alpha", &secret, false)
            .expect("second evaluation should succeed");
        assert_eq!(state.state_checksum, state_again.state_checksum);
        assert_ne!(
            state.encrypted_embedding_hex,
            state_again.encrypted_embedding_hex
        );
    }

    #[test]
    fn unconsented_voiceprint_is_rejected() {
        let secret = test_secret();
        let input = F42Input {
            speaker_label: "Bob".to_string(),
            consent_opt_in: false,
            embedding_vector: vec![0.1; 8],
            der_percent: 3.2,
        };

        let err = evaluate_f42_voiceprint(&input, "tenant-alpha", &secret, false)
            .expect_err("consent_opt_in=false must fail closed");
        assert_eq!(
            err,
            "voiceprint enrollment requires explicit consent_opt_in=true"
        );
    }

    #[test]
    fn degraded_mode_uses_anonymous_clustering() {
        let secret = test_secret();
        let input = F42Input {
            speaker_label: "Carol".to_string(),
            consent_opt_in: true,
            embedding_vector: vec![0.25; 12],
            der_percent: 4.0,
        };

        let state = evaluate_f42_voiceprint(&input, "tenant-beta", &secret, true)
            .expect("degraded evaluation should succeed");

        assert_eq!(state.speaker_label, "Carol");
        assert_eq!(state.embedding_dims, 12);
        assert!(!state.der_sla_met);
        assert_eq!(state.execution_mode, "ses2_anonymous_speaker_clustering");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
