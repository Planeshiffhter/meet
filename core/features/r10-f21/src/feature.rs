use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F21Input {
    pub route_key: String,
    pub baseline_p95_ms: u32,
    pub observed_p95_ms: u32,
    pub cache_ttl_secs: u32,
    pub singleflight_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F21PerfState {
    pub route_key: String,
    pub singleflight_key_sha256: String,
    pub latency_reduction_pct: f64,
    pub sla_met: bool,
    pub effective_ttl_secs: u32,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn sha256_hex(payload: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn evaluate_f21_perf(
    input: &F21Input,
    tenant_id: &str,
    degraded: bool,
) -> Result<F21PerfState, String> {
    if input.route_key.trim().is_empty() {
        return Err("route_key must not be empty".to_string());
    }
    if input.baseline_p95_ms == 0 {
        return Err("baseline_p95_ms must be greater than 0".to_string());
    }
    if !(5..=86_400).contains(&input.cache_ttl_secs) {
        return Err("cache_ttl_secs must be between 5 and 86400".to_string());
    }

    let singleflight_key_sha256 = sha256_hex(&format!("{tenant_id}|{}", input.route_key));

    let latency_reduction_pct = if input.observed_p95_ms >= input.baseline_p95_ms {
        0.0
    } else {
        let raw = (((input.baseline_p95_ms - input.observed_p95_ms) as f64)
            / (input.baseline_p95_ms as f64))
            * 100.0;
        (raw * 100.0).round() / 100.0
    };

    let sla_met = latency_reduction_pct >= 40.0 && !degraded;
    let effective_ttl_secs = if degraded { 0 } else { input.cache_ttl_secs };
    let execution_mode = if degraded {
        "ses2_direct_origin_bypass"
    } else if input.singleflight_enabled {
        "edge_singleflight_lru_cache"
    } else {
        "edge_lru_cache"
    }
    .to_string();

    let checksum_input = format!(
        "{}|{}|{:.2}|{}|{}|{}",
        input.route_key,
        singleflight_key_sha256,
        latency_reduction_pct,
        sla_met,
        effective_ttl_secs,
        execution_mode
    );
    let state_checksum = sha256_hex(&checksum_input);

    Ok(F21PerfState {
        route_key: input.route_key.clone(),
        singleflight_key_sha256,
        latency_reduction_pct,
        sla_met,
        effective_ttl_secs,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forty_pct_plus_reduction_meets_sla() {
        let input = F21Input {
            route_key: "/api/v1/meetings/summary".to_string(),
            baseline_p95_ms: 200,
            observed_p95_ms: 110,
            cache_ttl_secs: 60,
            singleflight_enabled: true,
        };

        let state = evaluate_f21_perf(&input, "tenant-alpha", false).expect("valid input");
        assert!((state.latency_reduction_pct - 45.0).abs() < f64::EPSILON);
        assert!(state.sla_met);
        assert_eq!(state.effective_ttl_secs, 60);
        assert_eq!(state.execution_mode, "edge_singleflight_lru_cache");
        assert_eq!(state.singleflight_key_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn invalid_baseline_or_ttl_rejected() {
        let zero_baseline = F21Input {
            route_key: "/api/v1/rooms".to_string(),
            baseline_p95_ms: 0,
            observed_p95_ms: 10,
            cache_ttl_secs: 30,
            singleflight_enabled: false,
        };
        assert!(evaluate_f21_perf(&zero_baseline, "tenant-alpha", false).is_err());

        let ttl_too_low = F21Input {
            route_key: "/api/v1/rooms".to_string(),
            baseline_p95_ms: 100,
            observed_p95_ms: 50,
            cache_ttl_secs: 4,
            singleflight_enabled: false,
        };
        assert!(evaluate_f21_perf(&ttl_too_low, "tenant-alpha", false).is_err());

        let ttl_too_high = F21Input {
            route_key: "/api/v1/rooms".to_string(),
            baseline_p95_ms: 100,
            observed_p95_ms: 50,
            cache_ttl_secs: 86_401,
            singleflight_enabled: false,
        };
        assert!(evaluate_f21_perf(&ttl_too_high, "tenant-alpha", false).is_err());
    }

    #[test]
    fn degraded_mode_uses_direct_origin_bypass() {
        let input = F21Input {
            route_key: "/api/v1/stream/events".to_string(),
            baseline_p95_ms: 250,
            observed_p95_ms: 100,
            cache_ttl_secs: 120,
            singleflight_enabled: true,
        };

        let state = evaluate_f21_perf(&input, "tenant-beta", true).expect("valid input");
        assert!((state.latency_reduction_pct - 60.0).abs() < f64::EPSILON);
        assert!(!state.sla_met);
        assert_eq!(state.effective_ttl_secs, 0);
        assert_eq!(state.execution_mode, "ses2_direct_origin_bypass");
    }
}
