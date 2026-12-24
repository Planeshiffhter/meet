#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};

/// Feature R10-F29 — R02 Multilingual TTS & R10 Voice Command Mode
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F29Input {
    pub locale: String,
    pub codec: String,
    pub vad_threshold: f64,
    pub utterance_text: String,
    pub measured_ttfa_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F29VoiceState {
    pub locale: String,
    pub codec: String,
    pub estimated_chunks: usize,
    pub ttfa_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

const ALLOWED_LOCALES: &[&str] = &["en-US", "hi-IN", "es-ES", "fr-FR", "de-DE", "ja-JP"];

pub fn evaluate_f29_voice(input: &F29Input, degraded: bool) -> Result<F29VoiceState, String> {
    if !ALLOWED_LOCALES.contains(&input.locale.trim()) {
        return Err(format!("unsupported BCP-47 locale '{}'", input.locale));
    }
    let codec = input.codec.trim().to_ascii_lowercase();
    if codec != "opus" && codec != "pcm16" {
        return Err(format!("unsupported audio codec '{codec}'"));
    }
    if !(0.1..=0.95).contains(&input.vad_threshold) {
        return Err("vad_threshold must be between 0.1 and 0.95".to_string());
    }
    if input.utterance_text.trim().is_empty() {
        return Err("utterance_text must be non-empty".to_string());
    }

    let estimated_chunks = input.utterance_text.len().div_ceil(64).max(1);
    let ttfa_sla_met = !degraded && input.measured_ttfa_ms < 220;
    let execution_mode = if degraded {
        "ses2_text_only_command_fallback".to_string()
    } else {
        "r02_silero_vad_streaming_tts".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f29|{}|{}|{}|{}|{}",
            input.locale, codec, estimated_chunks, ttfa_sla_met, execution_mode
        )
        .as_bytes(),
    );

    Ok(F29VoiceState {
        locale: input.locale.clone(),
        codec,
        estimated_chunks,
        ttfa_sla_met,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F30 — R34 Neural OCR & R43 Attachment Ingestion
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F30Input {
    pub attachment_name: String,
    pub mime_type: String,
    pub page_count: u32,
    pub ocr_confidence: f64,
    pub extracted_headers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F30OcrState {
    pub attachment_name: String,
    pub routed_engine: String,
    pub page_count: u32,
    pub markdown_table_header: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

const ALLOWED_MIMES: &[&str] = &["application/pdf", "image/png", "image/jpeg", "image/webp"];

pub fn evaluate_f30_ocr(input: &F30Input, degraded: bool) -> Result<F30OcrState, String> {
    if input.attachment_name.trim().is_empty() {
        return Err("attachment_name must be non-empty".to_string());
    }
    let mime = input.mime_type.trim().to_ascii_lowercase();
    if !ALLOWED_MIMES.contains(&mime.as_str()) {
        return Err(format!("unsupported attachment mime_type '{mime}'"));
    }
    if input.page_count == 0 || input.page_count > 500 {
        return Err("page_count must be between 1 and 500".to_string());
    }
    if !(0.0..=1.0).contains(&input.ocr_confidence) {
        return Err("ocr_confidence must be between 0.0 and 1.0".to_string());
    }

    let routed_engine = if degraded {
        "tesseract_plaintext_fallback".to_string()
    } else if input.ocr_confidence >= 0.88 {
        "tesseract_cpu_fastpath".to_string()
    } else if input.ocr_confidence >= 0.70 {
        "surya_paddle_layout".to_string()
    } else {
        "minicpm_v_neural_fallback".to_string()
    };

    let markdown_table_header = if input.extracted_headers.is_empty() {
        "| Field | Value |".to_string()
    } else {
        format!("| {} |", input.extracted_headers.join(" | "))
    };

    let execution_mode = if degraded {
        "ses2_tesseract_plaintext_only".to_string()
    } else {
        "r34_confidence_routed_neural_ocr".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f30|{}|{}|{}|{}|{}",
            input.attachment_name,
            routed_engine,
            input.page_count,
            markdown_table_header,
            execution_mode
        )
        .as_bytes(),
    );

    Ok(F30OcrState {
        attachment_name: input.attachment_name.clone(),
        routed_engine,
        page_count: input.page_count,
        markdown_table_header,
        execution_mode,
        state_checksum,
    })
}
