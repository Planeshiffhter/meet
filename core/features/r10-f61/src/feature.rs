//! Feature R10-F61: Accent-Robust Low-Resource LoRA Adapters.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F61Input {
    pub accent_region: String,
    pub zero_user_audio_training: bool,
    pub baseline_wer_pct: f64,
    pub adapted_wer_pct: f64,
    pub hot_loaded_ram: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F61LoraState {
    pub accent_region: String,
    pub wer_reduction_pct: f64,
    pub wer_sla_met: bool,
    pub zero_swap_lag: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f61_lora_adapters(
    input: &F61Input,
    degraded: bool,
) -> Result<F61LoraState, String> {
    if !input.zero_user_audio_training {
        return Err("zero_user_audio_training must be true (fail closed invariant)".to_string());
    }

    let accent_region = input.accent_region.trim();
    if accent_region.is_empty() || accent_region.chars().count() > 32 {
        return Err("accent_region must be non-empty and at most 32 characters".to_string());
    }

    if !input.baseline_wer_pct.is_finite()
        || input.baseline_wer_pct <= 0.0
        || input.baseline_wer_pct > 100.0
    {
        return Err("baseline_wer_pct must be finite and within (0.0, 100.0]".to_string());
    }

    if !input.adapted_wer_pct.is_finite()
        || input.adapted_wer_pct < 0.0
        || input.adapted_wer_pct > 100.0
    {
        return Err("adapted_wer_pct must be finite and within [0.0, 100.0]".to_string());
    }

    let wer_reduction_pct =
        ((input.baseline_wer_pct - input.adapted_wer_pct) / input.baseline_wer_pct * 100.0)
            .max(0.0);
    let wer_sla_met = !degraded && wer_reduction_pct >= 35.0;
    let zero_swap_lag = !degraded && input.hot_loaded_ram;
    let execution_mode = if degraded {
        "ses2_base_asr_without_lora"
    } else {
        "onnx_lora_hot_loaded_ram"
    };

    let mut hasher = Sha256::new();
    hasher.update(accent_region.as_bytes());
    hasher.update(b"|");
    hasher.update(format!("{wer_reduction_pct:.6}").as_bytes());
    hasher.update(b"|");
    hasher.update(if wer_sla_met { b"1" } else { b"0" });
    hasher.update(b"|");
    hasher.update(if zero_swap_lag { b"1" } else { b"0" });
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F61LoraState {
        accent_region: accent_region.to_string(),
        wer_reduction_pct,
        wer_sla_met,
        zero_swap_lag,
        execution_mode: execution_mode.to_string(),
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wer_reduction_meets_sla_with_hot_loaded_ram() {
        let input = F61Input {
            accent_region: "en-IN-punjab".to_string(),
            zero_user_audio_training: true,
            baseline_wer_pct: 20.0,
            adapted_wer_pct: 12.0,
            hot_loaded_ram: true,
        };

        let state = evaluate_f61_lora_adapters(&input, false).expect("valid input should succeed");
        assert_eq!(state.accent_region, "en-IN-punjab");
        assert!((state.wer_reduction_pct - 40.0).abs() < 1e-9);
        assert!(state.wer_sla_met);
        assert!(state.zero_swap_lag);
        assert_eq!(state.execution_mode, "onnx_lora_hot_loaded_ram");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_when_zero_user_audio_training_is_false() {
        let input = F61Input {
            accent_region: "en-NG".to_string(),
            zero_user_audio_training: false,
            baseline_wer_pct: 25.0,
            adapted_wer_pct: 14.0,
            hot_loaded_ram: true,
        };

        let err = evaluate_f61_lora_adapters(&input, false)
            .expect_err("must reject when zero_user_audio_training is false");
        assert!(err.contains("zero_user_audio_training"));
    }

    #[test]
    fn degraded_mode_uses_base_asr_fallback() {
        let input = F61Input {
            accent_region: "en-SG".to_string(),
            zero_user_audio_training: true,
            baseline_wer_pct: 18.0,
            adapted_wer_pct: 9.0,
            hot_loaded_ram: true,
        };

        let state = evaluate_f61_lora_adapters(&input, true).expect("degraded mode should succeed");
        assert_eq!(state.execution_mode, "ses2_base_asr_without_lora");
        assert!(!state.wer_sla_met);
        assert!(!state.zero_swap_lag);
        assert!((state.wer_reduction_pct - 50.0).abs() < 1e-9);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
