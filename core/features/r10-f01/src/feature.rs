use crate::resilience::validate_dag_acyclic;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ALLOWED_BACKENDS: [&str; 5] = [
    "coreaudio",
    "wasapi",
    "pipewire",
    "screencapturekit",
    "cpal",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F01Input {
    pub capture_backend: String,
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub pipeline_edges: Vec<(String, String)>,
    #[serde(default)]
    pub fallback_on_pool_degrade: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F01CompiledState {
    pub capture_backend: String,
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub topological_order: Vec<String>,
    pub execution_mode: String,
    pub checkpoint_digest: String,
}

pub fn compile_f01_state(input: &F01Input, degraded: bool) -> Result<F01CompiledState, String> {
    let capture_backend = input.capture_backend.trim().to_ascii_lowercase();
    if !ALLOWED_BACKENDS.contains(&capture_backend.as_str()) {
        return Err(format!(
            "unsupported capture_backend '{}'; expected one of {:?}",
            input.capture_backend, ALLOWED_BACKENDS
        ));
    }

    if !(8_000..=192_000).contains(&input.sample_rate_hz) {
        return Err(format!(
            "invalid sample_rate_hz {}; expected 8000..=192000",
            input.sample_rate_hz
        ));
    }

    if input.channels != 1 && input.channels != 2 {
        return Err(format!(
            "invalid channels {}; expected 1 or 2",
            input.channels
        ));
    }

    let topological_order = validate_dag_acyclic(&input.pipeline_edges)?;

    let execution_mode = if degraded {
        "ses2_deterministic_fallback"
    } else {
        "primary_zero_bot_capture"
    }
    .to_string();

    let mut hasher = Sha256::new();
    hasher.update(capture_backend.as_bytes());
    hasher.update(b"\0");
    hasher.update(input.sample_rate_hz.to_le_bytes());
    hasher.update(b"\0");
    hasher.update([input.channels]);
    hasher.update(b"\0");
    for node in &topological_order {
        hasher.update(node.as_bytes());
        hasher.update(b",");
    }
    hasher.update(b"\0");
    hasher.update(execution_mode.as_bytes());
    let checkpoint_digest = hex::encode(hasher.finalize());

    Ok(F01CompiledState {
        capture_backend,
        sample_rate_hz: input.sample_rate_hz,
        channels: input.channels,
        topological_order,
        execution_mode,
        checkpoint_digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_compile_normalizes_and_hashes_deterministically() {
        let input = F01Input {
            capture_backend: "CoreAudio".to_string(),
            sample_rate_hz: 48_000,
            channels: 2,
            pipeline_edges: vec![
                ("mic_capture".to_string(), "resample".to_string()),
                ("resample".to_string(), "ring_buffer".to_string()),
            ],
            fallback_on_pool_degrade: false,
        };

        let first = compile_f01_state(&input, false).expect("valid input should compile");
        let second = compile_f01_state(&input, false).expect("valid input should compile");

        assert_eq!(first, second);
        assert_eq!(first.capture_backend, "coreaudio");
        assert_eq!(first.sample_rate_hz, 48_000);
        assert_eq!(first.channels, 2);
        assert_eq!(first.execution_mode, "primary_zero_bot_capture");
        assert_eq!(first.checkpoint_digest.len(), 64);
        assert_eq!(
            first.topological_order,
            vec!["mic_capture", "resample", "ring_buffer"]
        );
    }

    #[test]
    fn cycle_rejection_returns_error() {
        let input = F01Input {
            capture_backend: "pipewire".to_string(),
            sample_rate_hz: 16_000,
            channels: 1,
            pipeline_edges: vec![
                ("capture".to_string(), "agc".to_string()),
                ("agc".to_string(), "capture".to_string()),
            ],
            fallback_on_pool_degrade: false,
        };

        let result = compile_f01_state(&input, false);
        assert!(result.is_err());
    }

    #[test]
    fn degraded_mode_selects_deterministic_fallback() {
        let input = F01Input {
            capture_backend: "wasapi".to_string(),
            sample_rate_hz: 44_100,
            channels: 1,
            pipeline_edges: vec![("loopback".to_string(), "sink".to_string())],
            fallback_on_pool_degrade: true,
        };

        let primary = compile_f01_state(&input, false).expect("primary compile should succeed");
        let degraded = compile_f01_state(&input, true).expect("degraded compile should succeed");

        assert_eq!(degraded.execution_mode, "ses2_deterministic_fallback");
        assert_ne!(primary.checkpoint_digest, degraded.checkpoint_digest);
    }
}
