use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F48Input {
    pub quantization: String,
    pub accelerator: String,
    pub rtf: f64,
    pub fp16_verify_pass: bool,
    pub offline_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F48QuantState {
    pub quantization: String,
    pub accelerator: String,
    pub rtf_sla_met: bool,
    pub estimated_speedup_x: f64,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f48_speculative_quant(
    input: &F48Input,
    degraded: bool,
) -> Result<F48QuantState, String> {
    if !input.offline_only {
        return Err("F48 requires offline_only=true (100% offline invariant)".to_string());
    }

    let normalized_quant = input.quantization.trim().to_ascii_uppercase();
    if !matches!(normalized_quant.as_str(), "INT4" | "INT8" | "FP16") {
        return Err(format!(
            "Invalid quantization '{}': expected INT4, INT8, or FP16",
            input.quantization
        ));
    }

    let normalized_accel = input.accelerator.trim().to_ascii_lowercase();
    if !matches!(
        normalized_accel.as_str(),
        "coreml_ane" | "vulkan" | "cuda" | "cpu"
    ) {
        return Err(format!(
            "Invalid accelerator '{}': expected coreml_ane, vulkan, cuda, or cpu",
            input.accelerator
        ));
    }

    if !input.rtf.is_finite() || input.rtf <= 0.0 || input.rtf > 5.0 {
        return Err(format!(
            "Invalid RTF {}: must be finite and within (0.0, 5.0]",
            input.rtf
        ));
    }

    let quantization = if degraded {
        "FP16".to_string()
    } else {
        normalized_quant
    };
    let accelerator = if degraded {
        "cpu".to_string()
    } else {
        normalized_accel
    };
    let rtf_sla_met = !degraded && input.rtf < 0.06 && input.fp16_verify_pass;
    let estimated_speedup_x = if degraded {
        1.0
    } else {
        (0.24 / input.rtf).clamp(1.0, 8.0)
    };
    let execution_mode = if degraded {
        "ses2_fp16_cpu_non_speculative".to_string()
    } else {
        "whisper_speculative_draft_target_quant".to_string()
    };

    let mut hasher = Sha256::new();
    let payload = format!(
        "{}|{}|{}|{:.6}|{}",
        quantization, accelerator, rtf_sla_met, estimated_speedup_x, execution_mode
    );
    hasher.update(payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F48QuantState {
        quantization,
        accelerator,
        rtf_sla_met,
        estimated_speedup_x,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int4_coreml_ane_passes_rtf_sla() {
        let input = F48Input {
            quantization: "int4".to_string(),
            accelerator: "CoreML_ANE".to_string(),
            rtf: 0.045,
            fp16_verify_pass: true,
            offline_only: true,
        };

        let state = evaluate_f48_speculative_quant(&input, false).expect("valid input");
        assert_eq!(state.quantization, "INT4");
        assert_eq!(state.accelerator, "coreml_ane");
        assert!(state.rtf_sla_met);
        assert!((state.estimated_speedup_x - (0.24 / 0.045)).abs() < 1e-9);
        assert_eq!(
            state.execution_mode,
            "whisper_speculative_draft_target_quant"
        );
        assert_eq!(state.state_checksum.len(), 64);

        let repeat = evaluate_f48_speculative_quant(&input, false).expect("valid repeat");
        assert_eq!(state, repeat);
    }

    #[test]
    fn rejects_invalid_quantization_and_online_mode() {
        let invalid_quant = F48Input {
            quantization: "INT2".to_string(),
            accelerator: "vulkan".to_string(),
            rtf: 0.045,
            fp16_verify_pass: true,
            offline_only: true,
        };
        assert!(evaluate_f48_speculative_quant(&invalid_quant, false).is_err());

        let online = F48Input {
            quantization: "INT8".to_string(),
            accelerator: "cuda".to_string(),
            rtf: 0.045,
            fp16_verify_pass: true,
            offline_only: false,
        };
        assert!(evaluate_f48_speculative_quant(&online, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_fp16_cpu_fallback() {
        let input = F48Input {
            quantization: "INT4".to_string(),
            accelerator: "coreml_ane".to_string(),
            rtf: 0.045,
            fp16_verify_pass: true,
            offline_only: true,
        };

        let state = evaluate_f48_speculative_quant(&input, true).expect("valid degraded call");
        assert_eq!(state.quantization, "FP16");
        assert_eq!(state.accelerator, "cpu");
        assert!(!state.rtf_sla_met);
        assert!((state.estimated_speedup_x - 1.0).abs() < f64::EPSILON);
        assert_eq!(state.execution_mode, "ses2_fp16_cpu_non_speculative");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
