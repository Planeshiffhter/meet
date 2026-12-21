use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Input telemetry and policy flags for the R10-F53 Hybrid Local-First to Cloud-Burst ASR Router.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F53Input {
    pub local_rtf: f64,
    pub battery_pct: u8,
    pub privacy_local_lock: bool,
    pub dropped_frames_on_switch: u32,
}

/// Evaluated routing state and integrity checksum for the R10-F53 router.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F53HybridRouteState {
    pub selected_target: String,
    pub zero_drop_sla_met: bool,
    pub privacy_locked: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

/// Evaluates whether ASR processing stays local or bursts to cloud under privacy,
/// degradation, real-time factor (RTF), and battery constraints.
pub fn evaluate_f53_hybrid_asr_router(
    input: &F53Input,
    degraded: bool,
) -> Result<F53HybridRouteState, String> {
    if !input.local_rtf.is_finite() || input.local_rtf <= 0.0 || input.local_rtf > 10.0 {
        return Err(format!(
            "invalid local_rtf {}: must be finite and in (0.0, 10.0]",
            input.local_rtf
        ));
    }
    if input.battery_pct > 100 {
        return Err(format!(
            "invalid battery_pct {}: must be in 0..=100",
            input.battery_pct
        ));
    }

    let selected_target = if input.privacy_local_lock {
        "local_locked"
    } else if degraded {
        "local_degraded_only"
    } else if input.local_rtf > 0.8 || input.battery_pct < 20 {
        "cloud_burst"
    } else {
        "local_primary"
    };

    let zero_drop_sla_met = !degraded && input.dropped_frames_on_switch == 0;
    let privacy_locked = input.privacy_local_lock;
    let execution_mode = if degraded {
        "ses2_local_only_no_burst"
    } else {
        "telemetry_policy_gated_router"
    };

    let mut hasher = Sha256::new();
    hasher.update(b"R10-F53|");
    hasher.update(input.local_rtf.to_bits().to_le_bytes());
    hasher.update([input.battery_pct]);
    hasher.update([u8::from(privacy_locked)]);
    hasher.update(input.dropped_frames_on_switch.to_le_bytes());
    hasher.update(selected_target.as_bytes());
    hasher.update(b"|");
    hasher.update([u8::from(zero_drop_sla_met)]);
    hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F53HybridRouteState {
        selected_target: selected_target.to_string(),
        zero_drop_sla_met,
        privacy_locked,
        execution_mode: execution_mode.to_string(),
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_local_lock_forces_local_even_with_high_rtf_and_low_battery() {
        let input = F53Input {
            local_rtf: 2.5,
            battery_pct: 5,
            privacy_local_lock: true,
            dropped_frames_on_switch: 0,
        };

        let state = evaluate_f53_hybrid_asr_router(&input, false).expect("valid input");
        assert_eq!(state.selected_target, "local_locked");
        assert!(state.privacy_locked);
        assert!(state.zero_drop_sla_met);
        assert_eq!(state.execution_mode, "telemetry_policy_gated_router");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn high_rtf_without_privacy_lock_bursts_to_cloud_with_zero_drops() {
        let input = F53Input {
            local_rtf: 1.25,
            battery_pct: 80,
            privacy_local_lock: false,
            dropped_frames_on_switch: 0,
        };

        let state = evaluate_f53_hybrid_asr_router(&input, false).expect("valid input");
        assert_eq!(state.selected_target, "cloud_burst");
        assert!(!state.privacy_locked);
        assert!(state.zero_drop_sla_met);
        assert_eq!(state.execution_mode, "telemetry_policy_gated_router");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn degraded_mode_forces_local_degraded_only() {
        let input = F53Input {
            local_rtf: 1.8,
            battery_pct: 10,
            privacy_local_lock: false,
            dropped_frames_on_switch: 0,
        };

        let state = evaluate_f53_hybrid_asr_router(&input, true).expect("valid input");
        assert_eq!(state.selected_target, "local_degraded_only");
        assert!(!state.privacy_locked);
        assert!(!state.zero_drop_sla_met);
        assert_eq!(state.execution_mode, "ses2_local_only_no_burst");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
