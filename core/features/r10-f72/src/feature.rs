use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F72Input {
    pub provider_wire_compat: String,
    pub transport: String,
    pub tenant_api_key_auth: bool,
    pub contract_tests_total: u32,
    pub contract_tests_passed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F72StreamingSdkState {
    pub provider_wire_compat: String,
    pub transport: String,
    pub sdk_dropin_pass_pct: f64,
    pub dropin_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f72_streaming_sdk(
    input: &F72Input,
    degraded: bool,
) -> Result<F72StreamingSdkState, String> {
    if !input.tenant_api_key_auth {
        return Err("tenant_api_key_auth must be true".to_string());
    }

    let provider_wire_compat = input.provider_wire_compat.trim().to_ascii_lowercase();
    if provider_wire_compat != "deepgram" && provider_wire_compat != "assemblyai" {
        return Err(format!(
            "unsupported provider_wire_compat: {}",
            provider_wire_compat
        ));
    }

    let transport = input.transport.trim().to_ascii_lowercase();
    if transport != "websocket" && transport != "grpc" {
        return Err(format!("unsupported transport: {}", transport));
    }

    if input.contract_tests_total < 1 || input.contract_tests_passed > input.contract_tests_total {
        return Err(format!(
            "invalid contract test counts: passed={} total={}",
            input.contract_tests_passed, input.contract_tests_total
        ));
    }

    let sdk_dropin_pass_pct =
        (f64::from(input.contract_tests_passed) / f64::from(input.contract_tests_total)) * 100.0;
    let dropin_sla_met = !degraded && input.contract_tests_passed == input.contract_tests_total;
    let execution_mode = if degraded {
        "ses2_rest_compat_fallback".to_string()
    } else {
        "wire_compatible_streaming_sdk_adapter".to_string()
    };

    let mut hasher = Sha256::new();
    hasher.update(provider_wire_compat.as_bytes());
    hasher.update(b"|");
    hasher.update(transport.as_bytes());
    hasher.update(b"|");
    hasher.update(format!("{sdk_dropin_pass_pct:.6}").as_bytes());
    hasher.update(b"|");
    hasher.update(if dropin_sla_met {
        b"true".as_slice()
    } else {
        b"false".as_slice()
    });
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F72StreamingSdkState {
        provider_wire_compat,
        transport,
        sdk_dropin_pass_pct,
        dropin_sla_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deepgram_websocket_full_pass_meets_sla() {
        let input = F72Input {
            provider_wire_compat: " Deepgram ".to_string(),
            transport: "WebSocket".to_string(),
            tenant_api_key_auth: true,
            contract_tests_total: 25,
            contract_tests_passed: 25,
        };

        let state = evaluate_f72_streaming_sdk(&input, false).expect("expected valid state");
        assert_eq!(state.provider_wire_compat, "deepgram");
        assert_eq!(state.transport, "websocket");
        assert!((state.sdk_dropin_pass_pct - 100.0).abs() < f64::EPSILON);
        assert!(state.dropin_sla_met);
        assert_eq!(
            state.execution_mode,
            "wire_compatible_streaming_sdk_adapter"
        );
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_unauthenticated_tenant() {
        let input = F72Input {
            provider_wire_compat: "assemblyai".to_string(),
            transport: "grpc".to_string(),
            tenant_api_key_auth: false,
            contract_tests_total: 10,
            contract_tests_passed: 10,
        };

        let err = evaluate_f72_streaming_sdk(&input, false).expect_err("expected auth failure");
        assert!(err.contains("tenant_api_key_auth"));
    }

    #[test]
    fn rejects_unsupported_provider() {
        let input = F72Input {
            provider_wire_compat: "whisper_custom".to_string(),
            transport: "websocket".to_string(),
            tenant_api_key_auth: true,
            contract_tests_total: 10,
            contract_tests_passed: 10,
        };

        let err = evaluate_f72_streaming_sdk(&input, false).expect_err("expected provider error");
        assert!(err.contains("unsupported provider_wire_compat"));
    }
}
