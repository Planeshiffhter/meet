use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F62Input {
    pub active_window_app: String,
    pub allowed_apps: Vec<String>,
    pub local_frame_diff_only: bool,
    pub slide_flips_total: u32,
    pub slide_flips_captured: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F62SlideOcrState {
    pub active_window_app: String,
    pub capture_permitted: bool,
    pub capture_rate_pct: f64,
    pub capture_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f62_slide_ocr(
    input: &F62Input,
    degraded: bool,
) -> Result<F62SlideOcrState, String> {
    if !input.local_frame_diff_only {
        return Err("local_frame_diff_only invariant must be true (fail closed)".to_string());
    }

    let active_window_app = input.active_window_app.trim();
    if active_window_app.is_empty() {
        return Err("active_window_app must be non-empty".to_string());
    }

    if input.allowed_apps.is_empty() {
        return Err("allowed_apps must be non-empty".to_string());
    }

    if input.slide_flips_total < 1 || input.slide_flips_captured > input.slide_flips_total {
        return Err(
            "slide_flips_total must be >= 1 and slide_flips_captured <= slide_flips_total"
                .to_string(),
        );
    }

    let allowlisted = input
        .allowed_apps
        .iter()
        .any(|a| a.trim().eq_ignore_ascii_case(active_window_app));

    let capture_permitted = !degraded && allowlisted;
    let capture_rate_pct = if capture_permitted {
        (f64::from(input.slide_flips_captured) / f64::from(input.slide_flips_total)) * 100.0
    } else {
        0.0
    };
    let capture_sla_met =
        capture_permitted && input.slide_flips_captured == input.slide_flips_total;
    let execution_mode = if degraded {
        "ses2_audio_only_no_screen_ocr"
    } else if !allowlisted {
        "blocked_unlisted_sensitive_window"
    } else {
        "local_keyframe_diff_ocr_sync"
    }
    .to_string();

    let payload = format!(
        "f62|{}|{}|{:.4}|{}|{}",
        active_window_app, capture_permitted, capture_rate_pct, capture_sla_met, execution_mode
    );
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F62SlideOcrState {
        active_window_app: active_window_app.to_string(),
        capture_permitted,
        capture_rate_pct,
        capture_sla_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlisted_app_with_full_capture_meets_sla() {
        let input = F62Input {
            active_window_app: "Keynote".to_string(),
            allowed_apps: vec!["keynote".to_string(), "PowerPoint".to_string()],
            local_frame_diff_only: true,
            slide_flips_total: 12,
            slide_flips_captured: 12,
        };

        let state = evaluate_f62_slide_ocr(&input, false).expect("valid input should succeed");
        assert!(state.capture_permitted);
        assert!((state.capture_rate_pct - 100.0).abs() < f64::EPSILON);
        assert!(state.capture_sla_met);
        assert_eq!(state.execution_mode, "local_keyframe_diff_ocr_sync");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn unlisted_sensitive_app_blocks_capture() {
        let input = F62Input {
            active_window_app: "1Password".to_string(),
            allowed_apps: vec!["Keynote".to_string(), "Google Slides".to_string()],
            local_frame_diff_only: true,
            slide_flips_total: 5,
            slide_flips_captured: 5,
        };

        let state = evaluate_f62_slide_ocr(&input, false).expect("valid input should succeed");
        assert!(!state.capture_permitted);
        assert!((state.capture_rate_pct - 0.0).abs() < f64::EPSILON);
        assert!(!state.capture_sla_met);
        assert_eq!(state.execution_mode, "blocked_unlisted_sensitive_window");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_non_local_frame_diff() {
        let input = F62Input {
            active_window_app: "Keynote".to_string(),
            allowed_apps: vec!["Keynote".to_string()],
            local_frame_diff_only: false,
            slide_flips_total: 4,
            slide_flips_captured: 4,
        };

        let result = evaluate_f62_slide_ocr(&input, false);
        assert!(result.is_err());
    }
}
