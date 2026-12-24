use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F76Input {
    pub dual_channel_lock: bool,
    pub word_count: u32,
    pub speaking_duration_secs: f64,
    pub pause_count: u32,
    pub interruption_count: u32,
    pub filler_word_count: u32,
    pub extraction_latency_ms: f64,
    pub wpm_error_margin: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F76CadenceTelemetryState {
    pub words_per_minute: f64,
    pub filler_rate_per_min: f64,
    pub interruptions_per_min: f64,
    pub pause_rate_per_min: f64,
    pub zero_llm_vocal_stats: bool,
    pub kpi_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn round_two_decimals(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub fn evaluate_f76_cadence_telemetry(
    input: &F76Input,
    degraded: bool,
) -> Result<F76CadenceTelemetryState, String> {
    if !input.dual_channel_lock {
        return Err("dual_channel_lock is required to mitigate cross-talk".to_string());
    }
    if !input.speaking_duration_secs.is_finite() || input.speaking_duration_secs <= 0.0 {
        return Err("speaking_duration_secs must be finite and greater than 0.0".to_string());
    }
    if !input.extraction_latency_ms.is_finite() || input.extraction_latency_ms < 0.0 {
        return Err("extraction_latency_ms must be finite and non-negative".to_string());
    }
    if !input.wpm_error_margin.is_finite() || input.wpm_error_margin < 0.0 {
        return Err("wpm_error_margin must be finite and non-negative".to_string());
    }

    let minutes = input.speaking_duration_secs / 60.0;
    let words_per_minute = round_two_decimals(f64::from(input.word_count) / minutes);
    let filler_rate_per_min = round_two_decimals(f64::from(input.filler_word_count) / minutes);
    let interruptions_per_min = round_two_decimals(f64::from(input.interruption_count) / minutes);
    let pause_rate_per_min = round_two_decimals(f64::from(input.pause_count) / minutes);

    let zero_llm_vocal_stats = true;
    let kpi_met = !degraded && input.extraction_latency_ms < 5.0 && input.wpm_error_margin <= 3.0;
    let execution_mode = if degraded {
        "local_wpm_only_degraded"
    } else {
        "rust_zero_llm_cadence_extractor"
    }
    .to_string();

    let payload = format!(
        "f76|wpm={:.2}|filler={:.2}|interruptions={:.2}|pauses={:.2}|zero_llm={}|kpi={}|mode={}",
        words_per_minute,
        filler_rate_per_min,
        interruptions_per_min,
        pause_rate_per_min,
        zero_llm_vocal_stats,
        kpi_met,
        execution_mode
    );
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F76CadenceTelemetryState {
        words_per_minute,
        filler_rate_per_min,
        interruptions_per_min,
        pause_rate_per_min,
        zero_llm_vocal_stats,
        kpi_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> F76Input {
        F76Input {
            dual_channel_lock: true,
            word_count: 150,
            speaking_duration_secs: 90.0,
            pause_count: 12,
            interruption_count: 3,
            filler_word_count: 5,
            extraction_latency_ms: 2.4,
            wpm_error_margin: 1.5,
        }
    }

    #[test]
    fn valid_sub_5ms_telemetry_meets_kpi_and_checksum_is_deterministic() {
        let input = valid_input();
        let state = evaluate_f76_cadence_telemetry(&input, false)
            .expect("valid input should produce telemetry state");

        assert!((state.words_per_minute - 100.0).abs() < f64::EPSILON);
        assert!((state.filler_rate_per_min - 3.33).abs() < f64::EPSILON);
        assert!((state.interruptions_per_min - 2.0).abs() < f64::EPSILON);
        assert!((state.pause_rate_per_min - 8.0).abs() < f64::EPSILON);
        assert!(state.zero_llm_vocal_stats);
        assert!(state.kpi_met);
        assert_eq!(state.execution_mode, "rust_zero_llm_cadence_extractor");
        assert_eq!(state.state_checksum.len(), 64);

        let repeat = evaluate_f76_cadence_telemetry(&input, false)
            .expect("repeat evaluation should succeed");
        assert_eq!(state, repeat);
    }

    #[test]
    fn fails_closed_when_dual_channel_lock_missing() {
        let mut input = valid_input();
        input.dual_channel_lock = false;

        let err = evaluate_f76_cadence_telemetry(&input, false)
            .expect_err("missing dual_channel_lock must fail closed");
        assert!(err.contains("dual_channel_lock"));
    }

    #[test]
    fn fails_closed_on_invalid_speaking_duration() {
        for invalid in [0.0, -10.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut input = valid_input();
            input.speaking_duration_secs = invalid;
            assert!(
                evaluate_f76_cadence_telemetry(&input, false).is_err(),
                "duration {invalid} should fail closed"
            );
        }
    }

    #[test]
    fn degraded_mode_sets_mode_and_clears_kpi() {
        let input = valid_input();
        let state = evaluate_f76_cadence_telemetry(&input, true)
            .expect("degraded mode with valid inputs should succeed");

        assert!((state.words_per_minute - 100.0).abs() < f64::EPSILON);
        assert!(state.zero_llm_vocal_stats);
        assert!(!state.kpi_met);
        assert_eq!(state.execution_mode, "local_wpm_only_degraded");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn fails_closed_on_invalid_latency_or_margin_and_checks_kpi_bounds() {
        let mut bad_latency = valid_input();
        bad_latency.extraction_latency_ms = -0.1;
        assert!(evaluate_f76_cadence_telemetry(&bad_latency, false).is_err());

        let mut bad_margin = valid_input();
        bad_margin.wpm_error_margin = f64::NAN;
        assert!(evaluate_f76_cadence_telemetry(&bad_margin, false).is_err());

        let mut at_latency_limit = valid_input();
        at_latency_limit.extraction_latency_ms = 5.0;
        let state = evaluate_f76_cadence_telemetry(&at_latency_limit, false)
            .expect("latency at 5.0 should succeed");
        assert!(!state.kpi_met);

        let mut over_margin_limit = valid_input();
        over_margin_limit.wpm_error_margin = 3.01;
        let state = evaluate_f76_cadence_telemetry(&over_margin_limit, false)
            .expect("margin over 3.0 should succeed");
        assert!(!state.kpi_met);
    }
}
