use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F11SpanSample {
    pub span_id: String,
    pub latency_ms: u32,
    pub is_error: bool,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F11Input {
    pub service_name: String,
    pub latency_threshold_ms: u32,
    pub cost_anomaly_usd: f64,
    pub head_sample_rate: f64,
    pub spans: Vec<F11SpanSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F11TelemetryState {
    pub service_name: String,
    pub retained_span_ids: Vec<String>,
    pub error_count: usize,
    pub anomaly_count: usize,
    pub slo_error_rate: f64,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn should_head_sample(span_id: &str, head_sample_rate: f64) -> bool {
    let digest = Sha256::digest(span_id.as_bytes());
    let sample_bucket = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    let normalized = f64::from(sample_bucket) / f64::from(u32::MAX);
    normalized <= head_sample_rate
}

pub fn evaluate_f11_telemetry(
    input: &F11Input,
    degraded: bool,
) -> Result<F11TelemetryState, String> {
    if input.service_name.trim().is_empty() {
        return Err("service_name must be non-empty".to_string());
    }
    if input.spans.is_empty() {
        return Err("spans must be non-empty".to_string());
    }
    if !input.head_sample_rate.is_finite() || !(0.0..=1.0).contains(&input.head_sample_rate) {
        return Err("head_sample_rate must be finite and within 0.0..=1.0".to_string());
    }
    if !input.cost_anomaly_usd.is_finite() || input.cost_anomaly_usd < 0.0 {
        return Err("cost_anomaly_usd must be finite and >= 0.0".to_string());
    }

    let mut retained_span_ids = Vec::new();
    let mut error_count = 0usize;
    let mut anomaly_count = 0usize;

    for span in &input.spans {
        let is_high_latency = span.latency_ms >= input.latency_threshold_ms;
        let is_cost_anomaly = span.cost_usd >= input.cost_anomaly_usd;
        let is_anomaly = is_high_latency || is_cost_anomaly;

        if span.is_error {
            error_count += 1;
        }
        if is_anomaly {
            anomaly_count += 1;
        }

        let must_retain = span.is_error || is_anomaly;
        let head_retained = !degraded && should_head_sample(&span.span_id, input.head_sample_rate);

        if must_retain || head_retained {
            retained_span_ids.push(span.span_id.clone());
        }
    }

    let slo_error_rate = error_count as f64 / input.spans.len() as f64;
    let execution_mode = if degraded {
        "ses2_error_only_tail_sampling".to_string()
    } else {
        "r07_head_tail_adaptive_sampling".to_string()
    };

    let mut hasher = Sha256::new();
    hasher.update(input.service_name.as_bytes());
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    hasher.update(b"|");
    for span_id in &retained_span_ids {
        hasher.update(span_id.as_bytes());
        hasher.update(b",");
    }
    hasher.update(b"|");
    hasher.update(error_count.to_le_bytes());
    hasher.update(anomaly_count.to_le_bytes());
    hasher.update(slo_error_rate.to_le_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F11TelemetryState {
        service_name: input.service_name.clone(),
        retained_span_ids,
        error_count,
        anomaly_count,
        slo_error_rate,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_span(span_id: &str, latency_ms: u32, is_error: bool, cost_usd: f64) -> F11SpanSample {
        F11SpanSample {
            span_id: span_id.to_string(),
            latency_ms,
            is_error,
            cost_usd,
        }
    }

    #[test]
    fn retains_all_errors_and_anomalies() {
        let input = F11Input {
            service_name: "meet-gateway".to_string(),
            latency_threshold_ms: 250,
            cost_anomaly_usd: 0.50,
            head_sample_rate: 0.0,
            spans: vec![
                sample_span("span-err", 40, true, 0.01),
                sample_span("span-lat", 300, false, 0.01),
                sample_span("span-cost", 50, false, 0.75),
                sample_span("span-ok", 20, false, 0.01),
            ],
        };

        let state = evaluate_f11_telemetry(&input, false).expect("valid telemetry input");
        assert_eq!(state.error_count, 1);
        assert_eq!(state.anomaly_count, 2);
        assert!((state.slo_error_rate - 0.25).abs() < f64::EPSILON);
        assert_eq!(state.execution_mode, "r07_head_tail_adaptive_sampling");
        assert!(state.retained_span_ids.contains(&"span-err".to_string()));
        assert!(state.retained_span_ids.contains(&"span-lat".to_string()));
        assert!(state.retained_span_ids.contains(&"span-cost".to_string()));
        assert!(!state.retained_span_ids.contains(&"span-ok".to_string()));
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_invalid_sample_rate_and_empty_spans() {
        let bad_rate = F11Input {
            service_name: "meet-gateway".to_string(),
            latency_threshold_ms: 200,
            cost_anomaly_usd: 0.25,
            head_sample_rate: 1.5,
            spans: vec![sample_span("span-1", 10, false, 0.01)],
        };
        assert!(evaluate_f11_telemetry(&bad_rate, false).is_err());

        let nan_rate = F11Input {
            head_sample_rate: f64::NAN,
            ..bad_rate.clone()
        };
        assert!(evaluate_f11_telemetry(&nan_rate, false).is_err());

        let empty_spans = F11Input {
            service_name: "meet-gateway".to_string(),
            latency_threshold_ms: 200,
            cost_anomaly_usd: 0.25,
            head_sample_rate: 0.5,
            spans: Vec::new(),
        };
        assert!(evaluate_f11_telemetry(&empty_spans, false).is_err());
    }

    #[test]
    fn degraded_mode_drops_normal_spans_and_keeps_errors() {
        let input = F11Input {
            service_name: "meet-worker".to_string(),
            latency_threshold_ms: 500,
            cost_anomaly_usd: 1.0,
            head_sample_rate: 1.0,
            spans: vec![
                sample_span("span-normal-1", 30, false, 0.02),
                sample_span("span-normal-2", 45, false, 0.03),
                sample_span("span-error", 60, true, 0.02),
            ],
        };

        let normal_state = evaluate_f11_telemetry(&input, false).expect("normal mode succeeds");
        assert_eq!(normal_state.retained_span_ids.len(), 3);

        let degraded_state = evaluate_f11_telemetry(&input, true).expect("degraded mode succeeds");
        assert_eq!(
            degraded_state.execution_mode,
            "ses2_error_only_tail_sampling"
        );
        assert_eq!(
            degraded_state.retained_span_ids,
            vec!["span-error".to_string()]
        );
        assert_eq!(degraded_state.error_count, 1);
        assert_eq!(degraded_state.anomaly_count, 0);
        assert_ne!(normal_state.state_checksum, degraded_state.state_checksum);
    }
}
