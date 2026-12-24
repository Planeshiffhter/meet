#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Feature R10-F24 — R01 Deterministic PDF & Branded Report Export
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F24Input {
    pub report_title: String,
    pub brand_primary_hex: String,
    pub export_format: String,
    pub body_html: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F24PdfExportState {
    pub report_title: String,
    pub export_format: String,
    pub sanitized_body: String,
    pub content_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f24_pdf_export(
    input: &F24Input,
    degraded: bool,
) -> Result<F24PdfExportState, String> {
    if input.report_title.trim().is_empty() {
        return Err("report_title must be non-empty".to_string());
    }
    let hex_color = input.brand_primary_hex.trim();
    if hex_color.len() != 7
        || !hex_color.starts_with('#')
        || !hex_color[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err("brand_primary_hex must be #RRGGBB".to_string());
    }

    let fmt = input.export_format.trim().to_ascii_lowercase();
    if !["pdf_a", "html", "markdown"].contains(&fmt.as_str()) {
        return Err(format!("unsupported export_format '{fmt}'"));
    }

    // Fail-closed XSS sanitization before piping to R01 Chromium/LibreOffice renderer
    let lower = input.body_html.to_ascii_lowercase();
    if lower.contains("<script") || lower.contains("javascript:") {
        return Err("body_html rejected: active script content is forbidden".to_string());
    }

    let sanitized_body = input.body_html.replace('<', "&lt;").replace('>', "&gt;");

    let effective_format = if degraded {
        "markdown".to_string()
    } else {
        fmt
    };
    let execution_mode = if degraded {
        "ses2_deterministic_markdown_fallback".to_string()
    } else {
        "r01_deterministic_pdf_a_render".to_string()
    };

    let content_digest_sha256 = sha256_hex(
        format!(
            "{}|{}|{}|{}",
            input.report_title, hex_color, effective_format, sanitized_body
        )
        .as_bytes(),
    );
    let state_checksum =
        sha256_hex(format!("f24|{content_digest_sha256}|{execution_mode}").as_bytes());

    Ok(F24PdfExportState {
        report_title: input.report_title.clone(),
        export_format: effective_format,
        sanitized_body,
        content_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F25 — R16 Feature Flags & Controlled Rollout SDK
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F25Input {
    pub flag_key: String,
    pub subject_id: String,
    pub rollout_percentage: u8,
    #[serde(default)]
    pub kill_switch: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F25FlagState {
    pub flag_key: String,
    pub subject_id: String,
    pub bucket: u16,
    pub enabled: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f25_feature_flag(
    input: &F25Input,
    tenant_id: &str,
    degraded: bool,
) -> Result<F25FlagState, String> {
    if input.flag_key.trim().is_empty() || input.subject_id.trim().is_empty() {
        return Err("flag_key and subject_id must be non-empty".to_string());
    }
    if input.rollout_percentage > 100 {
        return Err("rollout_percentage must be between 0 and 100".to_string());
    }

    // Deterministic sticky bucketing via SHA-256 (0..100)
    let mut hasher = Sha256::new();
    hasher.update(format!("{tenant_id}|{}|{}", input.flag_key, input.subject_id).as_bytes());
    let digest = hasher.finalize();
    let bucket = u16::from_be_bytes([digest[0], digest[1]]) % 100;

    let enabled = if degraded || input.kill_switch {
        false
    } else {
        bucket < u16::from(input.rollout_percentage)
    };

    let execution_mode = if degraded {
        "ses2_safe_default_off_fallback".to_string()
    } else if input.kill_switch {
        "r16_kill_switch_forced_off".to_string()
    } else {
        "r16_sha256_sticky_rollout".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f25|{}|{}|{}|{}|{}",
            input.flag_key, input.subject_id, bucket, enabled, execution_mode
        )
        .as_bytes(),
    );

    Ok(F25FlagState {
        flag_key: input.flag_key.clone(),
        subject_id: input.subject_id.clone(),
        bucket,
        enabled,
        execution_mode,
        state_checksum,
    })
}
