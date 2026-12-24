use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F52Input {
    pub snr_gain_db: f64,
    pub frame_latency_ms: f64,
    pub soft_mask_floor_db: f64,
    pub keyboard_suppress_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F52NoiseSuppressState {
    pub snr_gain_db: f64,
    pub frame_latency_ms: f64,
    pub snr_latency_sla_met: bool,
    pub voice_clipping_protected: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f52_noise_suppressor(
    input: &F52Input,
    degraded: bool,
) -> Result<F52NoiseSuppressState, String> {
    if !input.snr_gain_db.is_finite() || !(0.0..=40.0).contains(&input.snr_gain_db) {
        return Err("snr_gain_db must be finite and within [0.0, 40.0]".to_string());
    }
    if !input.frame_latency_ms.is_finite() || !(0.1..=50.0).contains(&input.frame_latency_ms) {
        return Err("frame_latency_ms must be finite and within [0.1, 50.0]".to_string());
    }
    if !input.soft_mask_floor_db.is_finite() || !(-30.0..=-3.0).contains(&input.soft_mask_floor_db)
    {
        return Err("soft_mask_floor_db must be finite and within [-30.0, -3.0]".to_string());
    }

    let snr_latency_sla_met =
        !degraded && input.snr_gain_db >= 12.0 && input.frame_latency_ms < 8.0;
    let voice_clipping_protected = input.soft_mask_floor_db >= -18.0;
    let execution_mode = if degraded {
        "ses2_rnnoise_lightweight_fallback"
    } else {
        "deepfilternet3_onnx_soft_mask"
    }
    .to_string();

    let mut hasher = Sha256::new();
    let payload = format!(
        "f52|{:.6}|{:.6}|{:.6}|{}|{}|{}|{}",
        input.snr_gain_db,
        input.frame_latency_ms,
        input.soft_mask_floor_db,
        input.keyboard_suppress_enabled,
        snr_latency_sla_met,
        voice_clipping_protected,
        execution_mode
    );
    hasher.update(payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F52NoiseSuppressState {
        snr_gain_db: input.snr_gain_db,
        frame_latency_ms: input.frame_latency_ms,
        snr_latency_sla_met,
        voice_clipping_protected,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_snr_low_latency_meets_sla() {
        let input = F52Input {
            snr_gain_db: 14.0,
            frame_latency_ms: 5.2,
            soft_mask_floor_db: -12.0,
            keyboard_suppress_enabled: true,
        };
        let state = evaluate_f52_noise_suppressor(&input, false).expect("valid input");
        assert!(state.snr_latency_sla_met);
        assert!(state.voice_clipping_protected);
        assert_eq!(state.execution_mode, "deepfilternet3_onnx_soft_mask");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn out_of_range_soft_mask_floor_rejected() {
        let input = F52Input {
            snr_gain_db: 14.0,
            frame_latency_ms: 5.2,
            soft_mask_floor_db: -35.0,
            keyboard_suppress_enabled: true,
        };
        let err = evaluate_f52_noise_suppressor(&input, false).expect_err("should reject");
        assert!(err.contains("soft_mask_floor_db"));
    }

    #[test]
    fn degraded_mode_uses_rnnoise_fallback() {
        let input = F52Input {
            snr_gain_db: 14.0,
            frame_latency_ms: 5.2,
            soft_mask_floor_db: -20.0,
            keyboard_suppress_enabled: false,
        };
        let state = evaluate_f52_noise_suppressor(&input, true).expect("valid input");
        assert!(!state.snr_latency_sla_met);
        assert!(!state.voice_clipping_protected);
        assert_eq!(state.execution_mode, "ses2_rnnoise_lightweight_fallback");
    }
}
