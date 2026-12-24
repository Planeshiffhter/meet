//! Feature R10-F16 — Frozen v1.0 OpenAPI/gRPC & Typed Client SDKs.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const SUPPORTED_SDK_TARGETS: &[&str] = &["typescript", "rust", "python", "go"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F16Input {
    pub contract_version: String,
    pub sdk_targets: Vec<String>,
    pub endpoints: BTreeMap<String, String>,
    #[serde(default)]
    pub freeze_lock: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F16SdkState {
    pub contract_version: String,
    pub sdk_targets: Vec<String>,
    pub contract_fingerprint_sha256: String,
    pub freeze_locked: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

/// Evaluates the frozen v1.0 OpenAPI/gRPC contract and typed client SDK state.
pub fn evaluate_f16_sdk(input: &F16Input, degraded: bool) -> Result<F16SdkState, String> {
    let version = input.contract_version.trim();
    if !version.starts_with("v1.") {
        if input.freeze_lock {
            return Err(format!(
                "freeze_lock violation: breaking contract_version '{version}' must start with 'v1.'"
            ));
        }
        return Err(format!(
            "invalid contract_version '{version}': must start with 'v1.'"
        ));
    }

    if input.endpoints.is_empty() {
        return Err("endpoints must be non-empty".to_string());
    }
    for path in input.endpoints.keys() {
        if !path.starts_with("/api/") {
            return Err(format!(
                "invalid endpoint path '{path}': every key must start with '/api/'"
            ));
        }
    }

    if input.sdk_targets.is_empty() {
        return Err("sdk_targets must be non-empty".to_string());
    }
    let mut normalized_targets = Vec::with_capacity(input.sdk_targets.len());
    for target in &input.sdk_targets {
        let lower = target.trim().to_ascii_lowercase();
        if !SUPPORTED_SDK_TARGETS.contains(&lower.as_str()) {
            return Err(format!(
                "unsupported sdk_target '{target}': allowed targets are typescript, rust, python, go"
            ));
        }
        normalized_targets.push(lower);
    }

    let mut fp_hasher = Sha256::new();
    fp_hasher.update(b"version:");
    fp_hasher.update(version.as_bytes());
    fp_hasher.update(b"\n");
    for (path, method_spec) in &input.endpoints {
        fp_hasher.update(path.as_bytes());
        fp_hasher.update(b"=");
        fp_hasher.update(method_spec.as_bytes());
        fp_hasher.update(b"\n");
    }
    let contract_fingerprint_sha256 = hex::encode(fp_hasher.finalize());

    let execution_mode = if degraded {
        "ses2_schema_validation_only".to_string()
    } else {
        "frozen_v1_openapi_grpc_codegen".to_string()
    };

    let mut state_hasher = Sha256::new();
    state_hasher.update(b"contract_version:");
    state_hasher.update(version.as_bytes());
    state_hasher.update(b"\nsdk_targets:");
    state_hasher.update(normalized_targets.join(",").as_bytes());
    state_hasher.update(b"\ncontract_fingerprint_sha256:");
    state_hasher.update(contract_fingerprint_sha256.as_bytes());
    state_hasher.update(b"\nfreeze_locked:");
    state_hasher.update(if input.freeze_lock {
        b"true".as_slice()
    } else {
        b"false".as_slice()
    });
    state_hasher.update(b"\nexecution_mode:");
    state_hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(state_hasher.finalize());

    Ok(F16SdkState {
        contract_version: version.to_string(),
        sdk_targets: normalized_targets,
        contract_fingerprint_sha256,
        freeze_locked: input.freeze_lock,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_endpoints() -> BTreeMap<String, String> {
        let mut endpoints = BTreeMap::new();
        endpoints.insert("/api/v1/rooms".to_string(), "GET,POST".to_string());
        endpoints.insert("/api/v1/sessions".to_string(), "GET,DELETE".to_string());
        endpoints
    }

    #[test]
    fn valid_v1_fingerprint_and_checksum() {
        let input = F16Input {
            contract_version: "v1.0.0".to_string(),
            sdk_targets: vec!["TypeScript".to_string(), "rust".to_string()],
            endpoints: sample_endpoints(),
            freeze_lock: true,
        };

        let state = evaluate_f16_sdk(&input, false).expect("valid v1.0 input should succeed");
        assert_eq!(state.contract_version, "v1.0.0");
        assert_eq!(state.sdk_targets, vec!["typescript", "rust"]);
        assert_eq!(state.contract_fingerprint_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
        assert!(state.freeze_locked);
        assert_eq!(state.execution_mode, "frozen_v1_openapi_grpc_codegen");

        // Determinism check with identical input.
        let repeat = evaluate_f16_sdk(&input, false).expect("repeat evaluation should succeed");
        assert_eq!(state, repeat);
    }

    #[test]
    fn rejects_unsupported_sdk_target_and_non_v1_version() {
        let bad_version = F16Input {
            contract_version: "v2.0.0".to_string(),
            sdk_targets: vec!["python".to_string()],
            endpoints: sample_endpoints(),
            freeze_lock: true,
        };
        let err = evaluate_f16_sdk(&bad_version, false).expect_err("non-v1 version must fail");
        assert!(err.contains("v1."));

        let bad_target = F16Input {
            contract_version: "v1.1.0".to_string(),
            sdk_targets: vec!["go".to_string(), "java".to_string()],
            endpoints: sample_endpoints(),
            freeze_lock: false,
        };
        let err = evaluate_f16_sdk(&bad_target, false).expect_err("unsupported target must fail");
        assert!(err.contains("java"));
    }

    #[test]
    fn degraded_mode_falls_back_to_schema_validation_only() {
        let input = F16Input {
            contract_version: "v1.0.2".to_string(),
            sdk_targets: vec!["python".to_string(), "go".to_string()],
            endpoints: sample_endpoints(),
            freeze_lock: false,
        };

        let normal = evaluate_f16_sdk(&input, false).expect("normal mode should succeed");
        let degraded = evaluate_f16_sdk(&input, true).expect("degraded mode should succeed");

        assert_eq!(degraded.execution_mode, "ses2_schema_validation_only");
        assert_eq!(
            degraded.contract_fingerprint_sha256,
            normal.contract_fingerprint_sha256
        );
        assert_ne!(degraded.state_checksum, normal.state_checksum);
    }
}
