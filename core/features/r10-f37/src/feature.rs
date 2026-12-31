use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const ALLOWED_CAPABILITIES: [&str; 4] = [
    "transcript:share",
    "summary:share",
    "action_items:sync",
    "analytics:aggregate",
];

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F37Input {
    pub partner_org_id: String,
    pub offered_capabilities: Vec<String>,
    pub requested_capabilities: Vec<String>,
    pub handshake_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F37FederationState {
    pub partner_org_id: String,
    pub negotiated_capabilities: Vec<String>,
    pub handshake_sla_met: bool,
    pub handshake_hmac_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f37_federation(
    input: &F37Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F37FederationState, String> {
    let partner_trimmed = input.partner_org_id.trim();
    if partner_trimmed.is_empty() {
        return Err("partner_org_id must not be empty".to_string());
    }
    if partner_trimmed == tenant_id.trim() {
        return Err("cannot federate with self".to_string());
    }

    for cap in input
        .offered_capabilities
        .iter()
        .chain(input.requested_capabilities.iter())
    {
        if !ALLOWED_CAPABILITIES.contains(&cap.as_str()) {
            return Err(format!("unknown federation capability: {cap}"));
        }
    }

    let offered: BTreeSet<&str> = input
        .offered_capabilities
        .iter()
        .map(String::as_str)
        .collect();
    let requested: BTreeSet<&str> = input
        .requested_capabilities
        .iter()
        .map(String::as_str)
        .collect();

    let mut negotiated_capabilities: Vec<String> = offered
        .intersection(&requested)
        .map(|cap| (*cap).to_string())
        .collect();

    if negotiated_capabilities.is_empty() {
        return Err("no common federation capabilities negotiated".to_string());
    }

    if degraded {
        if negotiated_capabilities
            .iter()
            .any(|cap| cap == "summary:share")
        {
            negotiated_capabilities = vec!["summary:share".to_string()];
        } else {
            negotiated_capabilities.truncate(1);
        }
    }

    let handshake_sla_met = !degraded && input.handshake_ms < 50;

    let hmac_payload = format!(
        "{tenant_id}|{}|{}",
        input.partner_org_id,
        negotiated_capabilities.join(",")
    );
    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
        .map_err(|err| format!("failed to initialize HMAC-SHA256: {err}"))?;
    mac.update(hmac_payload.as_bytes());
    let handshake_hmac_sha256 = hex::encode(mac.finalize().into_bytes());

    let execution_mode = if degraded {
        "ses2_readonly_summary_federation"
    } else {
        "r22_capability_federated_mesh"
    }
    .to_string();

    let mut hasher = Sha256::new();
    let checksum_payload = format!(
        "{tenant_id}|{}|{}|{handshake_sla_met}|{handshake_hmac_sha256}|{execution_mode}",
        input.partner_org_id,
        negotiated_capabilities.join(",")
    );
    hasher.update(checksum_payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F37FederationState {
        partner_org_id: input.partner_org_id.clone(),
        negotiated_capabilities,
        handshake_sla_met,
        handshake_hmac_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_signing_secret() -> SigningSecret {
        SigningSecret::new("f37-federation-unit-test-key-0123456789abcdef")
            .expect("valid test signing secret")
    }

    #[test]
    fn valid_capability_negotiation_and_hmac_signature() {
        let secret = test_signing_secret();
        let input = F37Input {
            partner_org_id: "org-partner-beta".to_string(),
            offered_capabilities: vec![
                "transcript:share".to_string(),
                "summary:share".to_string(),
                "analytics:aggregate".to_string(),
            ],
            requested_capabilities: vec![
                "summary:share".to_string(),
                "action_items:sync".to_string(),
                "transcript:share".to_string(),
            ],
            handshake_ms: 28,
        };

        let state = evaluate_f37_federation(&input, "org-alpha", &secret, false)
            .expect("federation negotiation should succeed");

        assert_eq!(state.partner_org_id, "org-partner-beta");
        assert_eq!(
            state.negotiated_capabilities,
            vec!["summary:share".to_string(), "transcript:share".to_string()]
        );
        assert!(state.handshake_sla_met);
        assert_eq!(state.execution_mode, "r22_capability_federated_mesh");
        assert_eq!(state.handshake_hmac_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);

        let mut expected_mac =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("valid hmac key");
        expected_mac.update(b"org-alpha|org-partner-beta|summary:share,transcript:share");
        assert_eq!(
            state.handshake_hmac_sha256,
            hex::encode(expected_mac.finalize().into_bytes())
        );
    }

    #[test]
    fn rejects_self_federation_and_unknown_capability() {
        let secret = test_signing_secret();

        let self_input = F37Input {
            partner_org_id: "  org-alpha  ".to_string(),
            offered_capabilities: vec!["summary:share".to_string()],
            requested_capabilities: vec!["summary:share".to_string()],
            handshake_ms: 15,
        };
        assert!(evaluate_f37_federation(&self_input, "org-alpha", &secret, false).is_err());

        let unknown_cap_input = F37Input {
            partner_org_id: "org-partner-gamma".to_string(),
            offered_capabilities: vec!["summary:share".to_string()],
            requested_capabilities: vec!["admin:override".to_string()],
            handshake_ms: 15,
        };
        assert!(evaluate_f37_federation(&unknown_cap_input, "org-alpha", &secret, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_readonly_summary_fallback() {
        let secret = test_signing_secret();

        let with_summary = F37Input {
            partner_org_id: "org-partner-delta".to_string(),
            offered_capabilities: vec![
                "transcript:share".to_string(),
                "summary:share".to_string(),
                "analytics:aggregate".to_string(),
            ],
            requested_capabilities: vec![
                "transcript:share".to_string(),
                "summary:share".to_string(),
                "analytics:aggregate".to_string(),
            ],
            handshake_ms: 20,
        };
        let state = evaluate_f37_federation(&with_summary, "org-alpha", &secret, true)
            .expect("degraded negotiation should succeed");
        assert_eq!(state.negotiated_capabilities, vec!["summary:share"]);
        assert!(!state.handshake_sla_met);
        assert_eq!(state.execution_mode, "ses2_readonly_summary_federation");

        let without_summary = F37Input {
            partner_org_id: "org-partner-epsilon".to_string(),
            offered_capabilities: vec![
                "transcript:share".to_string(),
                "action_items:sync".to_string(),
            ],
            requested_capabilities: vec![
                "transcript:share".to_string(),
                "action_items:sync".to_string(),
            ],
            handshake_ms: 20,
        };
        let fallback_state = evaluate_f37_federation(&without_summary, "org-alpha", &secret, true)
            .expect("degraded fallback without summary should succeed");
        assert_eq!(
            fallback_state.negotiated_capabilities,
            vec!["action_items:sync"]
        );
        assert!(!fallback_state.handshake_sla_met);
        assert_eq!(
            fallback_state.execution_mode,
            "ses2_readonly_summary_federation"
        );
    }
}
