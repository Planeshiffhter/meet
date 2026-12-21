use hex::encode as hex_encode;
use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const BOOT_SLA_LIMIT_SECS: u32 = 90;
const SHA256_PREFIX: &str = "sha256:";
const SHA256_HEX_LEN: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F31Input {
    pub release_tag: String,
    pub helm_chart_version: String,
    pub image_digests: Vec<String>,
    pub cold_boot_secs: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F31BundleState {
    pub release_tag: String,
    pub pinned_image_count: usize,
    pub boot_sla_met: bool,
    pub sbom_manifest_digest_sha256: String,
    pub release_signature_hmac: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f31_sovereign_bundle(
    input: &F31Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F31BundleState, String> {
    let release_tag = input.release_tag.trim();
    if release_tag.is_empty() {
        return Err("release_tag must not be empty".to_string());
    }

    let helm_chart_version = input.helm_chart_version.trim();
    if helm_chart_version.is_empty() {
        return Err("helm_chart_version must not be empty".to_string());
    }

    if input.image_digests.is_empty() {
        return Err("image_digests must not be empty".to_string());
    }

    let mut sorted_digests = Vec::with_capacity(input.image_digests.len());
    for digest in &input.image_digests {
        let trimmed = digest.trim();
        let Some(hex_part) = trimmed.strip_prefix(SHA256_PREFIX) else {
            return Err(format!(
                "image digest must start with '{SHA256_PREFIX}' (unpinned tags rejected): {trimmed}"
            ));
        };
        if hex_part.len() != SHA256_HEX_LEN || !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "image digest must have exactly {SHA256_HEX_LEN} ASCII hex characters after '{SHA256_PREFIX}': {trimmed}"
            ));
        }
        sorted_digests.push(trimmed.to_string());
    }
    sorted_digests.sort();

    let boot_sla_met = !degraded && input.cold_boot_secs < BOOT_SLA_LIMIT_SECS;

    let mut sbom_hasher = Sha256::new();
    sbom_hasher.update(release_tag.as_bytes());
    sbom_hasher.update(b"|");
    sbom_hasher.update(helm_chart_version.as_bytes());
    for digest in &sorted_digests {
        sbom_hasher.update(b"|");
        sbom_hasher.update(digest.as_bytes());
    }
    let sbom_manifest_digest_sha256 = hex_encode(sbom_hasher.finalize());

    let mut mac = Hmac::<Sha256>::new_from_slice(signing_secret.as_bytes())
        .map_err(|e| format!("failed to initialize release signing HMAC: {e}"))?;
    let signing_payload = format!("{tenant_id}|{sbom_manifest_digest_sha256}");
    mac.update(signing_payload.as_bytes());
    let release_signature_hmac = hex_encode(mac.finalize().into_bytes());

    let execution_mode = if degraded {
        "ses2_static_helm_rollback".to_string()
    } else {
        "r38_airgapped_gitops_reconcile".to_string()
    };

    let pinned_image_count = sorted_digests.len();

    let mut checksum_hasher = Sha256::new();
    checksum_hasher.update(tenant_id.as_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update(release_tag.as_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update(pinned_image_count.to_string().as_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update(if boot_sla_met { b"1" } else { b"0" });
    checksum_hasher.update(b"|");
    checksum_hasher.update(sbom_manifest_digest_sha256.as_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update(release_signature_hmac.as_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update(execution_mode.as_bytes());
    let state_checksum = hex_encode(checksum_hasher.finalize());

    Ok(F31BundleState {
        release_tag: release_tag.to_string(),
        pinned_image_count,
        boot_sla_met,
        sbom_manifest_digest_sha256,
        release_signature_hmac,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_secret() -> SigningSecret {
        SigningSecret::new("k9f2a8b4c7d1e3f5a0b2c4d6e8f0a1b3c5d7e9f1a3b5c7d9")
            .expect("valid signing secret")
    }

    fn valid_digest_a() -> String {
        format!("sha256:{}", "a".repeat(64))
    }

    fn valid_digest_b() -> String {
        format!("sha256:{}", "b".repeat(64))
    }

    #[test]
    fn valid_pinned_airgapped_bundle_passes_boot_sla() {
        let secret = test_secret();
        let input = F31Input {
            release_tag: "v2026.12.1-airgap".to_string(),
            helm_chart_version: "4.12.0".to_string(),
            image_digests: vec![valid_digest_b(), valid_digest_a()],
            cold_boot_secs: 42,
        };

        let state = evaluate_f31_sovereign_bundle(&input, "tenant-sovereign", &secret, false)
            .expect("valid bundle should succeed");

        assert_eq!(state.release_tag, "v2026.12.1-airgap");
        assert_eq!(state.pinned_image_count, 2);
        assert!(state.boot_sla_met);
        assert_eq!(state.execution_mode, "r38_airgapped_gitops_reconcile");
        assert_eq!(state.sbom_manifest_digest_sha256.len(), 64);
        assert_eq!(state.release_signature_hmac.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);

        let reordered = F31Input {
            release_tag: input.release_tag,
            helm_chart_version: input.helm_chart_version,
            image_digests: vec![valid_digest_a(), valid_digest_b()],
            cold_boot_secs: input.cold_boot_secs,
        };
        let state_reordered =
            evaluate_f31_sovereign_bundle(&reordered, "tenant-sovereign", &secret, false)
                .expect("reordered digests should succeed");
        assert_eq!(state, state_reordered);
    }

    #[test]
    fn unpinned_latest_image_digest_rejected() {
        let secret = test_secret();
        let input = F31Input {
            release_tag: "v2026.12.1-airgap".to_string(),
            helm_chart_version: "4.12.0".to_string(),
            image_digests: vec![
                valid_digest_a(),
                "registry.internal/meet/api:latest".to_string(),
            ],
            cold_boot_secs: 30,
        };

        let err = evaluate_f31_sovereign_bundle(&input, "tenant-sovereign", &secret, false)
            .expect_err("unpinned :latest tag must be rejected");
        assert!(err.contains("sha256:"));
    }

    #[test]
    fn degraded_mode_uses_static_helm_rollback() {
        let secret = test_secret();
        let input = F31Input {
            release_tag: "v2026.12.1-airgap".to_string(),
            helm_chart_version: "4.12.0".to_string(),
            image_digests: vec![valid_digest_a()],
            cold_boot_secs: 25,
        };

        let state = evaluate_f31_sovereign_bundle(&input, "tenant-sovereign", &secret, true)
            .expect("degraded bundle should evaluate");

        assert!(!state.boot_sla_met);
        assert_eq!(state.execution_mode, "ses2_static_helm_rollback");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
