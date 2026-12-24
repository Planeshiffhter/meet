use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F57Input {
    pub egress_blocked: bool,
    pub fips_tls_enabled: bool,
    pub runtime_backend: String,
    pub concurrent_streams: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F57ApplianceState {
    pub runtime_backend: String,
    pub active_stream_capacity: u32,
    pub throughput_sla_met: bool,
    pub sovereign_compliant: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f57_airgap_appliance(
    input: &F57Input,
    degraded: bool,
) -> Result<F57ApplianceState, String> {
    if !input.egress_blocked {
        return Err("egress_blocked must be true for air-gapped appliance".to_string());
    }
    if !input.fips_tls_enabled {
        return Err("fips_tls_enabled must be true for air-gapped appliance".to_string());
    }

    let runtime_backend = input.runtime_backend.to_ascii_lowercase();
    if runtime_backend != "triton" && runtime_backend != "onnx_runtime" {
        return Err(format!(
            "invalid runtime_backend '{}'; expected 'triton' or 'onnx_runtime'",
            input.runtime_backend
        ));
    }

    if !(1..=500).contains(&input.concurrent_streams) {
        return Err(format!(
            "concurrent_streams {} out of allowed range 1..=500",
            input.concurrent_streams
        ));
    }

    let active_stream_capacity = if degraded {
        input.concurrent_streams.min(32)
    } else {
        input.concurrent_streams
    };
    let throughput_sla_met = !degraded && input.concurrent_streams >= 200;
    let sovereign_compliant = input.egress_blocked && input.fips_tls_enabled;
    let execution_mode = if degraded {
        "ses2_cpu_onnx_airgap_fallback".to_string()
    } else {
        "oci_fips_airgap_grpc_ws_appliance".to_string()
    };

    let mut hasher = Sha256::new();
    hasher.update(runtime_backend.as_bytes());
    hasher.update(b"|");
    hasher.update(active_stream_capacity.to_le_bytes());
    hasher.update(b"|");
    hasher.update([u8::from(throughput_sla_met)]);
    hasher.update(b"|");
    hasher.update([u8::from(sovereign_compliant)]);
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F57ApplianceState {
        runtime_backend,
        active_stream_capacity,
        throughput_sla_met,
        sovereign_compliant,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triton_200_streams_fips_zero_egress_passes_sla() {
        let input = F57Input {
            egress_blocked: true,
            fips_tls_enabled: true,
            runtime_backend: "Triton".to_string(),
            concurrent_streams: 200,
        };

        let state = evaluate_f57_airgap_appliance(&input, false).expect("valid appliance input");
        assert_eq!(state.runtime_backend, "triton");
        assert_eq!(state.active_stream_capacity, 200);
        assert!(state.throughput_sla_met);
        assert!(state.sovereign_compliant);
        assert_eq!(state.execution_mode, "oci_fips_airgap_grpc_ws_appliance");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn egress_unblocked_or_fips_disabled_rejected() {
        let unblocked = F57Input {
            egress_blocked: false,
            fips_tls_enabled: true,
            runtime_backend: "triton".to_string(),
            concurrent_streams: 200,
        };
        assert!(evaluate_f57_airgap_appliance(&unblocked, false).is_err());

        let no_fips = F57Input {
            egress_blocked: true,
            fips_tls_enabled: false,
            runtime_backend: "onnx_runtime".to_string(),
            concurrent_streams: 200,
        };
        assert!(evaluate_f57_airgap_appliance(&no_fips, false).is_err());
    }

    #[test]
    fn degraded_mode_caps_capacity_to_cpu_fallback() {
        let input = F57Input {
            egress_blocked: true,
            fips_tls_enabled: true,
            runtime_backend: "onnx_runtime".to_string(),
            concurrent_streams: 250,
        };

        let state = evaluate_f57_airgap_appliance(&input, true).expect("valid degraded input");
        assert_eq!(state.runtime_backend, "onnx_runtime");
        assert_eq!(state.active_stream_capacity, 32);
        assert!(!state.throughput_sla_met);
        assert!(state.sovereign_compliant);
        assert_eq!(state.execution_mode, "ses2_cpu_onnx_airgap_fallback");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
