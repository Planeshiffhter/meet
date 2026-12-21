use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

const ALLOWED_CAPABILITY_SCOPES: &[&str] = &["mcp:read", "mcp:summarize", "mcp:action_write"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F12Input {
    pub tool_name: String,
    pub required_fields: Vec<String>,
    pub arguments: Value,
    pub capability_scope: String,
    #[serde(default)]
    pub requires_hitl_approval: bool,
    #[serde(default)]
    pub hitl_approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F12McpState {
    pub tool_name: String,
    pub approval_status: String,
    pub capability_scope: String,
    pub invocation_receipt_hmac_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f12_mcp(
    input: &F12Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F12McpState, String> {
    let tool_name = input.tool_name.trim();
    if tool_name.is_empty() {
        return Err("tool_name must not be empty".to_string());
    }

    let args_obj = input
        .arguments
        .as_object()
        .ok_or_else(|| "arguments must be a JSON object".to_string())?;

    for field in &input.required_fields {
        match args_obj.get(field) {
            Some(value) if !value.is_null() => {}
            _ => {
                return Err(format!("missing or null required argument field: {field}"));
            }
        }
    }

    let capability_scope = input.capability_scope.as_str();
    if !ALLOWED_CAPABILITY_SCOPES.contains(&capability_scope) {
        return Err(format!("disallowed capability_scope: {capability_scope}"));
    }

    if degraded && capability_scope == "mcp:action_write" {
        return Err("write MCP tools disabled in degraded mode".to_string());
    }

    let approval_status = if input.requires_hitl_approval && !input.hitl_approved {
        "pending_hitl_approval"
    } else {
        "approved"
    };

    let receipt_payload = format!(
        "{tenant_id}|{}|{}|{approval_status}",
        input.tool_name, input.capability_scope
    );
    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
        .map_err(|err| format!("failed to initialize HMAC-SHA256: {err}"))?;
    mac.update(receipt_payload.as_bytes());
    let invocation_receipt_hmac_sha256 = hex::encode(mac.finalize().into_bytes());

    let execution_mode = if degraded {
        "ses2_readonly_mcp_proxy"
    } else {
        "own20_typed_mcp_gateway"
    };

    let checksum_payload = format!(
        "{}|{}|{}|{}|{}",
        input.tool_name,
        approval_status,
        input.capability_scope,
        invocation_receipt_hmac_sha256,
        execution_mode
    );
    let mut hasher = Sha256::new();
    hasher.update(checksum_payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F12McpState {
        tool_name: input.tool_name.clone(),
        approval_status: approval_status.to_string(),
        capability_scope: input.capability_scope.clone(),
        invocation_receipt_hmac_sha256,
        execution_mode: execution_mode.to_string(),
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_secret() -> SigningSecret {
        SigningSecret::new("unit-key-material-f12-mcp-contract-0123456789abcdef")
            .expect("valid signing secret")
    }

    #[test]
    fn valid_schema_hitl_pending_and_approved() {
        let secret = test_secret();
        let pending_input = F12Input {
            tool_name: "meeting.create_action_item".to_string(),
            required_fields: vec!["title".to_string(), "owner".to_string()],
            arguments: json!({
                "title": "Finalize Q3 architecture",
                "owner": "alice@example.com"
            }),
            capability_scope: "mcp:action_write".to_string(),
            requires_hitl_approval: true,
            hitl_approved: false,
        };

        let pending = evaluate_f12_mcp(&pending_input, "tenant-alpha", &secret, false)
            .expect("pending state should succeed");
        assert_eq!(pending.tool_name, "meeting.create_action_item");
        assert_eq!(pending.approval_status, "pending_hitl_approval");
        assert_eq!(pending.capability_scope, "mcp:action_write");
        assert_eq!(pending.execution_mode, "own20_typed_mcp_gateway");
        assert_eq!(pending.invocation_receipt_hmac_sha256.len(), 64);
        assert_eq!(pending.state_checksum.len(), 64);

        let mut approved_input = pending_input;
        approved_input.hitl_approved = true;
        let approved = evaluate_f12_mcp(&approved_input, "tenant-alpha", &secret, false)
            .expect("approved state should succeed");
        assert_eq!(approved.approval_status, "approved");
        assert_ne!(
            pending.invocation_receipt_hmac_sha256,
            approved.invocation_receipt_hmac_sha256
        );
        assert_ne!(pending.state_checksum, approved.state_checksum);
    }

    #[test]
    fn missing_required_field_and_disallowed_capability_rejected() {
        let secret = test_secret();

        let missing_field = F12Input {
            tool_name: "meeting.summarize".to_string(),
            required_fields: vec!["transcript_id".to_string(), "locale".to_string()],
            arguments: json!({
                "transcript_id": "tr-101",
                "locale": null
            }),
            capability_scope: "mcp:summarize".to_string(),
            requires_hitl_approval: false,
            hitl_approved: false,
        };
        let err = evaluate_f12_mcp(&missing_field, "tenant-alpha", &secret, false)
            .expect_err("null required field must fail");
        assert!(err.contains("locale"));

        let bad_scope = F12Input {
            tool_name: "meeting.delete_all".to_string(),
            required_fields: vec!["confirm".to_string()],
            arguments: json!({ "confirm": true }),
            capability_scope: "mcp:admin_drop".to_string(),
            requires_hitl_approval: false,
            hitl_approved: false,
        };
        let err = evaluate_f12_mcp(&bad_scope, "tenant-alpha", &secret, false)
            .expect_err("disallowed capability scope must fail");
        assert!(err.contains("mcp:admin_drop"));
    }

    #[test]
    fn degraded_mode_rejects_write_tool() {
        let secret = test_secret();

        let write_input = F12Input {
            tool_name: "meeting.update_notes".to_string(),
            required_fields: vec!["meeting_id".to_string()],
            arguments: json!({ "meeting_id": "mtg-42" }),
            capability_scope: "mcp:action_write".to_string(),
            requires_hitl_approval: false,
            hitl_approved: false,
        };
        let err = evaluate_f12_mcp(&write_input, "tenant-alpha", &secret, true)
            .expect_err("write tool must be rejected in degraded mode");
        assert_eq!(err, "write MCP tools disabled in degraded mode");

        let read_input = F12Input {
            tool_name: "meeting.read_transcript".to_string(),
            required_fields: vec!["meeting_id".to_string()],
            arguments: json!({ "meeting_id": "mtg-42" }),
            capability_scope: "mcp:read".to_string(),
            requires_hitl_approval: false,
            hitl_approved: false,
        };
        let state = evaluate_f12_mcp(&read_input, "tenant-alpha", &secret, true)
            .expect("read tool should work in degraded mode");
        assert_eq!(state.execution_mode, "ses2_readonly_mcp_proxy");
        assert_eq!(state.approval_status, "approved");
    }
}
