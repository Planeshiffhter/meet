use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F43Input {
    pub eot_latency_ms: u32,
    pub prosody_score: f64,
    pub semantic_completion_prob: f64,
    pub hesitation_threshold: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F43TurnVadState {
    pub turn_decision: String,
    pub combined_eot_score: f64,
    pub sub_80ms_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f43_semantic_turn_vad(
    input: &F43Input,
    degraded: bool,
) -> Result<F43TurnVadState, String> {
    if !input.prosody_score.is_finite() || !(0.0..=1.0).contains(&input.prosody_score) {
        return Err("prosody_score must be finite and within 0.0..=1.0".to_string());
    }
    if !input.semantic_completion_prob.is_finite()
        || !(0.0..=1.0).contains(&input.semantic_completion_prob)
    {
        return Err("semantic_completion_prob must be finite and within 0.0..=1.0".to_string());
    }
    if !input.hesitation_threshold.is_finite()
        || !(0.1..=0.95).contains(&input.hesitation_threshold)
    {
        return Err("hesitation_threshold must be finite and within 0.1..=0.95".to_string());
    }

    let combined_eot_score = if degraded {
        input.prosody_score
    } else {
        0.4 * input.prosody_score + 0.6 * input.semantic_completion_prob
    };

    let turn_decision = if combined_eot_score >= input.hesitation_threshold {
        "turn_complete"
    } else if combined_eot_score >= input.hesitation_threshold * 0.65 {
        "hold_hesitation"
    } else {
        "active_speech"
    };

    let sub_80ms_sla_met = !degraded && input.eot_latency_ms < 80;

    let execution_mode = if degraded {
        "ses2_silero_energy_vad_only"
    } else {
        "silero_plus_onnx_semantic_eot"
    };

    let mut hasher = Sha256::new();
    hasher.update(turn_decision.as_bytes());
    hasher.update(b"|");
    hasher.update(combined_eot_score.to_bits().to_le_bytes());
    hasher.update(b"|");
    hasher.update([u8::from(sub_80ms_sla_met)]);
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F43TurnVadState {
        turn_decision: turn_decision.to_string(),
        combined_eot_score,
        sub_80ms_sla_met,
        execution_mode: execution_mode.to_string(),
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_80ms_complete_turn_passes_sla() {
        let input = F43Input {
            eot_latency_ms: 45,
            prosody_score: 0.85,
            semantic_completion_prob: 0.90,
            hesitation_threshold: 0.80,
        };
        let state = evaluate_f43_semantic_turn_vad(&input, false).expect("valid input");
        assert_eq!(state.turn_decision, "turn_complete");
        assert!((state.combined_eot_score - 0.88).abs() < 1e-12);
        assert!(state.sub_80ms_sla_met);
        assert_eq!(state.execution_mode, "silero_plus_onnx_semantic_eot");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn out_of_range_probability_rejected() {
        let input = F43Input {
            eot_latency_ms: 50,
            prosody_score: 0.5,
            semantic_completion_prob: 1.2,
            hesitation_threshold: 0.7,
        };
        assert!(evaluate_f43_semantic_turn_vad(&input, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_silero_energy_fallback() {
        let input = F43Input {
            eot_latency_ms: 30,
            prosody_score: 0.60,
            semantic_completion_prob: 0.95,
            hesitation_threshold: 0.80,
        };
        let state = evaluate_f43_semantic_turn_vad(&input, true).expect("valid input");
        assert_eq!(state.turn_decision, "hold_hesitation");
        assert!((state.combined_eot_score - 0.60).abs() < 1e-12);
        assert!(!state.sub_80ms_sla_met);
        assert_eq!(state.execution_mode, "ses2_silero_energy_vad_only");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
