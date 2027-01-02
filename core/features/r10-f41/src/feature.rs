//! Feature R10-F41 — Neural Full-Duplex AEC & Double-Talk Guard.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct F41Input {
    pub sample_rate_hz: u32,
    pub erle_db: f64,
    pub frame_latency_ms: f64,
    pub clock_drift_ppm: i32,
    pub double_talk_guard_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F41AecState {
    pub sample_rate_hz: u32,
    pub adaptive_resampler_ratio: f64,
    pub kpi_sla_met: bool,
    pub aec_profile_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn sha256_hex(payload: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn evaluate_f41_neural_aec(input: &F41Input, degraded: bool) -> Result<F41AecState, String> {
    if input.sample_rate_hz != 16_000 && input.sample_rate_hz != 48_000 {
        return Err(format!(
            "invalid sample_rate_hz: {} (expected 16000 or 48000)",
            input.sample_rate_hz
        ));
    }

    if !input.erle_db.is_finite() || input.erle_db < 0.0 {
        return Err(format!(
            "invalid erle_db: {} (must be finite and >= 0.0)",
            input.erle_db
        ));
    }

    if !input.frame_latency_ms.is_finite() || input.frame_latency_ms <= 0.0 {
        return Err(format!(
            "invalid frame_latency_ms: {} (must be finite and > 0.0)",
            input.frame_latency_ms
        ));
    }

    if input.clock_drift_ppm.unsigned_abs() > 500 {
        return Err(format!(
            "excessive clock_drift_ppm: {} (must be within -500..=500)",
            input.clock_drift_ppm
        ));
    }

    let adaptive_resampler_ratio = 1.0 + (f64::from(input.clock_drift_ppm) / 1_000_000.0);
    let kpi_sla_met = !degraded
        && input.erle_db >= 28.0
        && input.frame_latency_ms < 10.0
        && input.double_talk_guard_enabled;
    let execution_mode = if degraded {
        "ses2_linear_nlms_fallback".to_string()
    } else {
        "onnx_aec3_dtln_full_duplex".to_string()
    };

    let profile_payload = format!(
        "f41_profile|sr={}|erle={:.6}|lat={:.6}|drift={}|dtg={}",
        input.sample_rate_hz,
        input.erle_db,
        input.frame_latency_ms,
        input.clock_drift_ppm,
        input.double_talk_guard_enabled
    );
    let aec_profile_digest_sha256 = sha256_hex(&profile_payload);

    let state_payload = format!(
        "f41_state|sr={}|ratio={:.12}|sla={}|mode={}|profile={}",
        input.sample_rate_hz,
        adaptive_resampler_ratio,
        kpi_sla_met,
        execution_mode,
        aec_profile_digest_sha256
    );
    let state_checksum = sha256_hex(&state_payload);

    Ok(F41AecState {
        sample_rate_hz: input.sample_rate_hz,
        adaptive_resampler_ratio,
        kpi_sla_met,
        aec_profile_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_48khz_aec3_profile_meets_sla() {
        let input = F41Input {
            sample_rate_hz: 48_000,
            erle_db: 32.5,
            frame_latency_ms: 8.2,
            clock_drift_ppm: 120,
            double_talk_guard_enabled: true,
        };

        let state = evaluate_f41_neural_aec(&input, false).expect("valid 48kHz input should pass");
        assert_eq!(state.sample_rate_hz, 48_000);
        assert!((state.adaptive_resampler_ratio - 1.000_12).abs() < 1e-12);
        assert!(state.kpi_sla_met);
        assert_eq!(state.execution_mode, "onnx_aec3_dtln_full_duplex");
        assert_eq!(state.aec_profile_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn invalid_sample_rate_or_clock_drift_rejected() {
        let bad_rate = F41Input {
            sample_rate_hz: 44_100,
            erle_db: 30.0,
            frame_latency_ms: 6.0,
            clock_drift_ppm: 0,
            double_talk_guard_enabled: true,
        };
        assert!(evaluate_f41_neural_aec(&bad_rate, false).is_err());

        let bad_drift = F41Input {
            sample_rate_hz: 16_000,
            erle_db: 30.0,
            frame_latency_ms: 6.0,
            clock_drift_ppm: 501,
            double_talk_guard_enabled: true,
        };
        assert!(evaluate_f41_neural_aec(&bad_drift, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_linear_nlms_fallback() {
        let input = F41Input {
            sample_rate_hz: 16_000,
            erle_db: 29.0,
            frame_latency_ms: 7.5,
            clock_drift_ppm: -50,
            double_talk_guard_enabled: true,
        };

        let state = evaluate_f41_neural_aec(&input, true).expect("degraded input should pass");
        assert!(!state.kpi_sla_met);
        assert_eq!(state.execution_mode, "ses2_linear_nlms_fallback");
        assert!((state.adaptive_resampler_ratio - 0.999_95).abs() < 1e-12);
        assert_eq!(state.aec_profile_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
