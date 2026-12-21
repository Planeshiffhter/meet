use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F46Input {
    pub os_platform: String,
    pub capture_api: String,
    pub cpu_usage_pct: f64,
    pub bot_joins_count: u32,
    pub local_raw_pcm_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F46AudioTapState {
    pub os_platform: String,
    pub capture_api: String,
    pub dual_channel_separated: bool,
    pub kpi_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn compute_state_checksum(
    os_platform: &str,
    capture_api: &str,
    dual_channel_separated: bool,
    kpi_sla_met: bool,
    execution_mode: &str,
    input: &F46Input,
) -> String {
    let payload = format!(
        "os={os_platform}|api={capture_api}|dual={dual_channel_separated}|sla={kpi_sla_met}|mode={execution_mode}|cpu={:.6}|bots={}|local_pcm={}",
        input.cpu_usage_pct, input.bot_joins_count, input.local_raw_pcm_only
    );
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn evaluate_f46_botless_audio_tap(
    input: &F46Input,
    degraded: bool,
) -> Result<F46AudioTapState, String> {
    if input.bot_joins_count > 0 {
        return Err(format!(
            "botless audio tap requires 0 bot joins, got {}",
            input.bot_joins_count
        ));
    }

    if !input.local_raw_pcm_only {
        return Err("botless audio tap requires local_raw_pcm_only to be true".to_string());
    }

    let os_normalized = input.os_platform.trim().to_ascii_lowercase();
    let api_normalized = input.capture_api.trim().to_ascii_lowercase();

    let valid_pairing = matches!(
        (os_normalized.as_str(), api_normalized.as_str()),
        ("macos", "coreaudio")
            | ("macos", "screencapturekit")
            | ("windows", "wasapi")
            | ("linux", "pipewire")
    );

    if !valid_pairing {
        return Err(format!(
            "unsupported os_platform/capture_api pairing: {}/{}",
            input.os_platform, input.capture_api
        ));
    }

    if !input.cpu_usage_pct.is_finite() || !(0.0..=100.0).contains(&input.cpu_usage_pct) {
        return Err(format!(
            "cpu_usage_pct must be finite and within 0.0..=100.0, got {}",
            input.cpu_usage_pct
        ));
    }

    let dual_channel_separated = !degraded;
    let kpi_sla_met = !degraded && input.cpu_usage_pct < 1.0 && input.bot_joins_count == 0;
    let execution_mode = if degraded {
        "ses2_single_channel_mic_fallback".to_string()
    } else {
        "os_dual_channel_botless_pcm".to_string()
    };

    let state_checksum = compute_state_checksum(
        &os_normalized,
        &api_normalized,
        dual_channel_separated,
        kpi_sla_met,
        &execution_mode,
        input,
    );

    Ok(F46AudioTapState {
        os_platform: os_normalized,
        capture_api: api_normalized,
        dual_channel_separated,
        kpi_sla_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_macos_screencapturekit_meets_sla() {
        let input = F46Input {
            os_platform: "macOS".to_string(),
            capture_api: "ScreenCaptureKit".to_string(),
            cpu_usage_pct: 0.45,
            bot_joins_count: 0,
            local_raw_pcm_only: true,
        };

        let state = evaluate_f46_botless_audio_tap(&input, false)
            .expect("valid macOS ScreenCaptureKit input should succeed");

        assert_eq!(state.os_platform, "macos");
        assert_eq!(state.capture_api, "screencapturekit");
        assert!(state.dual_channel_separated);
        assert!(state.kpi_sla_met);
        assert_eq!(state.execution_mode, "os_dual_channel_botless_pcm");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_nonzero_bot_joins_and_mismatched_os_api() {
        let bot_join_input = F46Input {
            os_platform: "windows".to_string(),
            capture_api: "wasapi".to_string(),
            cpu_usage_pct: 0.5,
            bot_joins_count: 1,
            local_raw_pcm_only: true,
        };
        assert!(evaluate_f46_botless_audio_tap(&bot_join_input, false).is_err());

        let mismatch_input = F46Input {
            os_platform: "linux".to_string(),
            capture_api: "coreaudio".to_string(),
            cpu_usage_pct: 0.5,
            bot_joins_count: 0,
            local_raw_pcm_only: true,
        };
        assert!(evaluate_f46_botless_audio_tap(&mismatch_input, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_single_channel_mic_fallback() {
        let input = F46Input {
            os_platform: "linux".to_string(),
            capture_api: "pipewire".to_string(),
            cpu_usage_pct: 0.3,
            bot_joins_count: 0,
            local_raw_pcm_only: true,
        };

        let state = evaluate_f46_botless_audio_tap(&input, true)
            .expect("valid degraded input should return fallback state");

        assert!(!state.dual_channel_separated);
        assert!(!state.kpi_sla_met);
        assert_eq!(state.execution_mode, "ses2_single_channel_mic_fallback");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
