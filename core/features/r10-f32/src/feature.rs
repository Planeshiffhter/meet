use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ALLOWED_CAPABILITIES: [&str; 4] = [
    "transcript:read",
    "summary:read",
    "webhook:emit",
    "ui:panel",
];

const READONLY_CAPABILITIES: [&str; 2] = ["transcript:read", "summary:read"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F32Input {
    pub plugin_id: String,
    pub wasm_sha256: String,
    pub requested_capabilities: Vec<String>,
    pub cold_start_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F32PluginState {
    pub plugin_id: String,
    pub granted_capabilities: Vec<String>,
    pub cold_start_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f32_plugin_sandbox(
    input: &F32Input,
    degraded: bool,
) -> Result<F32PluginState, String> {
    if input.plugin_id.trim().is_empty() {
        return Err("plugin_id must be non-empty".to_string());
    }

    if input.wasm_sha256.len() != 64 || !input.wasm_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("wasm_sha256 must be a 64-character ASCII hex digest".to_string());
    }

    if input.requested_capabilities.is_empty() {
        return Err("requested_capabilities must be non-empty".to_string());
    }

    let mut deduped = BTreeSet::new();
    for cap in &input.requested_capabilities {
        if !ALLOWED_CAPABILITIES.contains(&cap.as_str()) {
            return Err(format!("disallowed capability requested: {cap}"));
        }
        deduped.insert(cap.as_str());
    }

    let granted_capabilities: Vec<String> = if degraded {
        deduped
            .into_iter()
            .filter(|cap| READONLY_CAPABILITIES.contains(cap))
            .map(str::to_string)
            .collect()
    } else {
        deduped.into_iter().map(str::to_string).collect()
    };

    let cold_start_sla_met = !degraded && input.cold_start_ms < 20;
    let execution_mode = if degraded {
        "ses2_readonly_hook_bypass".to_string()
    } else {
        "r22_capability_wasm_sandbox".to_string()
    };

    let mut hasher = Sha256::new();
    hasher.update(input.plugin_id.as_bytes());
    hasher.update(b"|");
    hasher.update(input.wasm_sha256.as_bytes());
    hasher.update(b"|");
    hasher.update(granted_capabilities.join(",").as_bytes());
    hasher.update(b"|");
    hasher.update(if cold_start_sla_met { b"1" } else { b"0" });
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F32PluginState {
        plugin_id: input.plugin_id.clone(),
        granted_capabilities,
        cold_start_sla_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_sha256() -> String {
        "a".repeat(64)
    }

    #[test]
    fn allowed_capabilities_pass_with_sla() {
        let input = F32Input {
            plugin_id: "plugin-notes-sync".to_string(),
            wasm_sha256: valid_sha256(),
            requested_capabilities: vec![
                "webhook:emit".to_string(),
                "transcript:read".to_string(),
                "ui:panel".to_string(),
                "transcript:read".to_string(),
            ],
            cold_start_ms: 14,
        };

        let state = evaluate_f32_plugin_sandbox(&input, false).expect("valid plugin should pass");
        assert_eq!(state.plugin_id, "plugin-notes-sync");
        assert_eq!(
            state.granted_capabilities,
            vec!["transcript:read", "ui:panel", "webhook:emit"]
        );
        assert!(state.cold_start_sla_met);
        assert_eq!(state.execution_mode, "r22_capability_wasm_sandbox");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn privileged_capability_rejected() {
        let input = F32Input {
            plugin_id: "plugin-bad".to_string(),
            wasm_sha256: valid_sha256(),
            requested_capabilities: vec!["transcript:read".to_string(), "shell:exec".to_string()],
            cold_start_ms: 10,
        };

        let err = evaluate_f32_plugin_sandbox(&input, false).expect_err("shell:exec must fail");
        assert!(err.contains("shell:exec"));
    }

    #[test]
    fn degraded_mode_strips_to_readonly_capabilities() {
        let input = F32Input {
            plugin_id: "plugin-degraded".to_string(),
            wasm_sha256: valid_sha256(),
            requested_capabilities: vec![
                "summary:read".to_string(),
                "webhook:emit".to_string(),
                "ui:panel".to_string(),
                "transcript:read".to_string(),
            ],
            cold_start_ms: 5,
        };

        let state = evaluate_f32_plugin_sandbox(&input, true).expect("degraded mode should pass");
        assert_eq!(
            state.granted_capabilities,
            vec!["summary:read", "transcript:read"]
        );
        assert!(!state.cold_start_sla_met);
        assert_eq!(state.execution_mode, "ses2_readonly_hook_bypass");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
