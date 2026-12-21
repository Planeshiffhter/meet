#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};

/// Feature R10-F64 — Non-Speech Acoustic Event Tagging
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcousticEvent {
    pub cue_class: String,
    pub timestamp_ms: u64,
    pub confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F64Input {
    pub local_inference: bool,
    pub f1_score_pct: f64,
    pub detected_events: Vec<AcousticEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F64AcousticState {
    pub accepted_tags: Vec<String>,
    pub filtered_low_confidence_count: usize,
    pub f1_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f64_acoustic_events(
    input: &F64Input,
    degraded: bool,
) -> Result<F64AcousticState, String> {
    if !input.local_inference {
        return Err("local_inference must be true for non-speech acoustic tagging".to_string());
    }
    if !input.f1_score_pct.is_finite() || !(0.0..=100.0).contains(&input.f1_score_pct) {
        return Err("f1_score_pct must be within [0.0, 100.0]".to_string());
    }
    if input.detected_events.is_empty() {
        return Err("detected_events must contain at least one acoustic event".to_string());
    }

    let mut accepted_tags = Vec::new();
    let mut filtered_low_confidence_count = 0usize;

    for ev in &input.detected_events {
        let cue = ev.cue_class.trim().to_ascii_lowercase();
        if cue.is_empty() {
            return Err("cue_class cannot be empty".to_string());
        }
        if !ev.confidence.is_finite() || !(0.0..=1.0).contains(&ev.confidence) {
            return Err("event confidence must be within [0.0, 1.0]".to_string());
        }
        if degraded || ev.confidence <= 0.8 {
            filtered_low_confidence_count += 1;
        } else {
            accepted_tags.push(format!("[{cue}]@{}", ev.timestamp_ms));
        }
    }

    let f1_sla_met = !degraded && input.f1_score_pct > 88.0;
    let execution_mode = if degraded {
        "ses2_speech_only_tags_suppressed".to_string()
    } else {
        "onnx_beats_ast_local_tagger".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f64|accepted:{}|filtered:{filtered_low_confidence_count}|f1:{:.2}|{execution_mode}",
            accepted_tags.join(","),
            input.f1_score_pct
        )
        .as_bytes(),
    );

    Ok(F64AcousticState {
        accepted_tags,
        filtered_low_confidence_count,
        f1_sla_met,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F65 — Ultra-Low-Power Mobile Background Capture
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F65Input {
    pub platform: String,
    pub encrypted_local_store: bool,
    pub foreground_audio_service: bool,
    pub battery_draw_pct_per_hr: f64,
    pub continuous_hours: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F65MobileCaptureState {
    pub platform: String,
    pub battery_sla_met: bool,
    pub endurance_sla_met: bool,
    pub os_kill_protected: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f65_mobile_capture(
    input: &F65Input,
    degraded: bool,
) -> Result<F65MobileCaptureState, String> {
    if !input.encrypted_local_store {
        return Err("encrypted_local_store must be true for offline mobile capture".to_string());
    }
    let platform = input.platform.trim().to_ascii_lowercase();
    if !matches!(platform.as_str(), "ios_swift" | "android_kotlin") {
        return Err("platform must be ios_swift or android_kotlin".to_string());
    }
    if !input.battery_draw_pct_per_hr.is_finite()
        || input.battery_draw_pct_per_hr <= 0.0
        || input.battery_draw_pct_per_hr > 100.0
    {
        return Err("battery_draw_pct_per_hr must be within (0.0, 100.0]".to_string());
    }
    if !input.continuous_hours.is_finite()
        || input.continuous_hours <= 0.0
        || input.continuous_hours > 72.0
    {
        return Err("continuous_hours must be within (0.0, 72.0]".to_string());
    }

    let battery_sla_met = !degraded && input.battery_draw_pct_per_hr < 4.0;
    let endurance_sla_met = !degraded && input.continuous_hours >= 8.0;
    let os_kill_protected = input.foreground_audio_service;
    let execution_mode = if degraded {
        "ses2_low_bitrate_opus_fallback".to_string()
    } else {
        format!("silero_vad_opus_{platform}")
    };

    let state_checksum = sha256_hex(
        format!(
            "f65|{platform}|bat:{:.2}|hrs:{:.1}|fg:{os_kill_protected}|{execution_mode}",
            input.battery_draw_pct_per_hr, input.continuous_hours
        )
        .as_bytes(),
    );

    Ok(F65MobileCaptureState {
        platform,
        battery_sla_met,
        endurance_sla_met,
        os_kill_protected,
        execution_mode,
        state_checksum,
    })
}
