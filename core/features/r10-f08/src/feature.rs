use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

const SUPPORTED_PROVIDERS: &[&str] = &["jira", "linear", "hubspot", "salesforce", "github"];
const ALLOWED_CAPABILITIES: &[&str] =
    &["issue:create", "issue:update", "crm:note", "crm:deal_sync"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F08Input {
    pub provider: String,
    pub target_url: String,
    pub external_project_key: String,
    pub requested_capabilities: Vec<String>,
    pub summary_markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F08SyncState {
    pub provider: String,
    pub target_url: String,
    pub external_project_key: String,
    pub granted_capabilities: Vec<String>,
    pub webhook_signature_hmac_sha256: String,
    pub delivery_status: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f08_crm_sync(
    input: &F08Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F08SyncState, String> {
    let provider = input.provider.trim().to_ascii_lowercase();
    if !SUPPORTED_PROVIDERS.contains(&provider.as_str()) {
        return Err(format!("unsupported CRM/issue provider: {provider}"));
    }

    if !input.target_url.starts_with("https://")
        || input.target_url.chars().any(char::is_whitespace)
    {
        return Err("target_url must start with https:// and contain no whitespace".to_string());
    }

    let external_project_key = input.external_project_key.trim();
    if external_project_key.is_empty() {
        return Err("external_project_key must be non-empty".to_string());
    }

    if input.summary_markdown.trim().is_empty() {
        return Err("summary_markdown must be non-empty".to_string());
    }

    if input.requested_capabilities.is_empty() {
        return Err("requested_capabilities must be non-empty".to_string());
    }

    let mut granted_capabilities = Vec::with_capacity(input.requested_capabilities.len());
    for cap in &input.requested_capabilities {
        if !ALLOWED_CAPABILITIES.contains(&cap.as_str()) {
            return Err(format!("unapproved sandbox capability requested: {cap}"));
        }
        granted_capabilities.push(cap.clone());
    }

    let signing_payload = format!(
        "{tenant_id}|{provider}|{external_project_key}|{}",
        input.summary_markdown
    );
    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
        .map_err(|err| format!("failed to initialize HMAC-SHA256 signer: {err}"))?;
    mac.update(signing_payload.as_bytes());
    let webhook_signature_hmac_sha256 = hex::encode(mac.finalize().into_bytes());

    let delivery_status = if degraded {
        "queued_durable_retry"
    } else {
        "dispatched_signed_hook"
    }
    .to_string();

    let execution_mode = if degraded {
        "ses2_durable_outbox_fallback"
    } else {
        "sandboxed_crm_sync_runtime"
    }
    .to_string();

    let checksum_payload = format!(
        "{tenant_id}|{provider}|{}|{external_project_key}|{}|{webhook_signature_hmac_sha256}|{delivery_status}|{execution_mode}",
        input.target_url,
        granted_capabilities.join(",")
    );
    let state_checksum = hex::encode(Sha256::digest(checksum_payload.as_bytes()));

    Ok(F08SyncState {
        provider,
        target_url: input.target_url.clone(),
        external_project_key: external_project_key.to_string(),
        granted_capabilities,
        webhook_signature_hmac_sha256,
        delivery_status,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_signing_secret() -> SigningSecret {
        SigningSecret::new("k9xP2mQ7vL4nR8wT1yZ6cB3fH5jD0sA9gK2m")
            .expect("valid test signing secret")
    }

    #[test]
    fn valid_signed_sync_hook_dispatches() {
        let secret = test_signing_secret();
        let input = F08Input {
            provider: "Jira".to_string(),
            target_url: "https://hooks.example.com/crm/jira".to_string(),
            external_project_key: "MEET-42".to_string(),
            requested_capabilities: vec!["issue:create".to_string(), "issue:update".to_string()],
            summary_markdown: "## Action Items\n- Ship F08".to_string(),
        };

        let state = evaluate_f08_crm_sync(&input, "tenant-alpha", &secret, false)
            .expect("expected valid sync hook state");

        assert_eq!(state.provider, "jira");
        assert_eq!(state.target_url, "https://hooks.example.com/crm/jira");
        assert_eq!(state.external_project_key, "MEET-42");
        assert_eq!(
            state.granted_capabilities,
            vec!["issue:create".to_string(), "issue:update".to_string()]
        );
        assert_eq!(state.delivery_status, "dispatched_signed_hook");
        assert_eq!(state.execution_mode, "sandboxed_crm_sync_runtime");
        assert_eq!(state.webhook_signature_hmac_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);

        let repeat = evaluate_f08_crm_sync(&input, "tenant-alpha", &secret, false)
            .expect("expected deterministic repeat result");
        assert_eq!(state, repeat);
    }

    #[test]
    fn rejects_unapproved_capability_and_non_https_url() {
        let secret = test_signing_secret();

        let bad_cap = F08Input {
            provider: "github".to_string(),
            target_url: "https://hooks.example.com/github".to_string(),
            external_project_key: "org/repo".to_string(),
            requested_capabilities: vec!["issue:create".to_string(), "shell:exec".to_string()],
            summary_markdown: "Summary".to_string(),
        };
        assert!(evaluate_f08_crm_sync(&bad_cap, "tenant-alpha", &secret, false).is_err());

        let non_https = F08Input {
            provider: "linear".to_string(),
            target_url: "http://hooks.example.com/linear".to_string(),
            external_project_key: "ENG".to_string(),
            requested_capabilities: vec!["issue:create".to_string()],
            summary_markdown: "Summary".to_string(),
        };
        assert!(evaluate_f08_crm_sync(&non_https, "tenant-alpha", &secret, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_durable_outbox_fallback() {
        let secret = test_signing_secret();
        let input = F08Input {
            provider: "hubspot".to_string(),
            target_url: "https://hooks.example.com/hubspot".to_string(),
            external_project_key: "DEAL-900".to_string(),
            requested_capabilities: vec!["crm:note".to_string(), "crm:deal_sync".to_string()],
            summary_markdown: "Follow up on renewal".to_string(),
        };

        let state = evaluate_f08_crm_sync(&input, "tenant-beta", &secret, true)
            .expect("expected degraded mode outbox state");

        assert_eq!(state.provider, "hubspot");
        assert_eq!(state.delivery_status, "queued_durable_retry");
        assert_eq!(state.execution_mode, "ses2_durable_outbox_fallback");
        assert_eq!(state.webhook_signature_hmac_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
