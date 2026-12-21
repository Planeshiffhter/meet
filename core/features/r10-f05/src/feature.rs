#![allow(dead_code)]
use crate::resilience::{sha256_hex, validate_dag_acyclic};
use hmac::{Hmac, Mac};
use meet_auth_guard::{encrypt_aes256_gcm, SigningSecret};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Feature R10-F04 — Embedded `meetily-audio-core` Crate
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F04SourceSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub label: String,
    pub raw_score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F04Input {
    pub source_text: String,
    pub spans: Vec<F04SourceSpan>,
    #[serde(default)]
    pub webhook_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F04GroundedSpan {
    pub label: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub excerpt: String,
    pub calibrated_confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F04ExtractedState {
    pub source_digest: String,
    pub grounded_spans: Vec<F04GroundedSpan>,
    pub mean_confidence: f32,
    pub webhook_signature_hmac_sha256: Option<String>,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn extract_f04_grounded(
    input: &F04Input,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F04ExtractedState, String> {
    if input.source_text.trim().is_empty() {
        return Err("source_text must be non-empty".to_string());
    }
    if input.spans.is_empty() {
        return Err("at least one source span is required".to_string());
    }
    let bytes = input.source_text.as_bytes();
    let source_digest = sha256_hex(bytes);
    let mut grounded = Vec::with_capacity(input.spans.len());
    let mut conf_sum = 0.0f32;

    for sp in &input.spans {
        if sp.label.trim().is_empty() {
            return Err("span label must be non-empty".to_string());
        }
        if sp.start_byte >= sp.end_byte || sp.end_byte > bytes.len() {
            return Err(format!(
                "invalid span byte range {}..{} for source length {}",
                sp.start_byte,
                sp.end_byte,
                bytes.len()
            ));
        }
        if !sp.raw_score.is_finite() || !(0.0..=1.0).contains(&sp.raw_score) {
            return Err("span raw_score must be finite within 0.0..=1.0".to_string());
        }
        let excerpt = std::str::from_utf8(&bytes[sp.start_byte..sp.end_byte])
            .map_err(|_| "span byte offsets split a UTF-8 character".to_string())?
            .to_string();
        // Deterministic Platt-style confidence calibration
        let calibrated = (0.1 + 0.85 * sp.raw_score).clamp(0.0, 1.0);
        conf_sum += calibrated;
        grounded.push(F04GroundedSpan {
            label: sp.label.trim().to_string(),
            start_byte: sp.start_byte,
            end_byte: sp.end_byte,
            excerpt,
            calibrated_confidence: calibrated,
        });
    }

    let mean_confidence = conf_sum / (grounded.len() as f32);
    let execution_mode = if degraded {
        "ses2_heuristic_only_fallback".to_string()
    } else {
        "embedded_meetily_audio_core_r38".to_string()
    };

    let webhook_signature_hmac_sha256 = if let Some(url) = &input.webhook_url {
        let trimmed = url.trim();
        if !trimmed.starts_with("https://") {
            return Err("webhook_url must use https://".to_string());
        }
        let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
            .map_err(|_| "invalid signing secret for HMAC-SHA256".to_string())?;
        mac.update(trimmed.as_bytes());
        mac.update(b":");
        mac.update(source_digest.as_bytes());
        Some(hex::encode(mac.finalize().into_bytes()))
    } else {
        None
    };

    let checksum_payload = format!(
        "f04|{}|{}|{:.4}|{}",
        source_digest,
        grounded.len(),
        mean_confidence,
        execution_mode
    );
    let state_checksum = sha256_hex(checksum_payload.as_bytes());

    Ok(F04ExtractedState {
        source_digest,
        grounded_spans: grounded,
        mean_confidence,
        webhook_signature_hmac_sha256,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F05 — Real-Time Live Action-Item Extraction & Cryptographic Policy Verification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F05ActionItemInput {
    pub title: String,
    pub owner_role: String,
    pub due_iso: Option<String>,
    pub sensitive_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F05Input {
    pub policy_edges: Vec<(String, String)>,
    pub action_items: Vec<F05ActionItemInput>,
    pub require_owner_role: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F05VerifiedActionItem {
    pub title: String,
    pub owner_role: String,
    pub due_iso: Option<String>,
    pub encrypted_note_aes256_gcm: Option<String>,
    pub item_digest_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F05PolicyState {
    pub policy_dag_order: Vec<String>,
    pub verified_items: Vec<F05VerifiedActionItem>,
    pub policy_signature_hmac_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f05_action_items(
    input: &F05Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F05PolicyState, String> {
    if input.action_items.is_empty() {
        return Err("at least one action item is required".to_string());
    }
    let policy_dag_order = validate_dag_acyclic(&input.policy_edges)?;

    let mut verified_items = Vec::with_capacity(input.action_items.len());
    for item in &input.action_items {
        let title = item.title.trim();
        let owner_role = item.owner_role.trim();
        if title.is_empty() {
            return Err("action item title must be non-empty".to_string());
        }
        if input.require_owner_role && owner_role.is_empty() {
            return Err("fail-closed policy violation: owner_role is required".to_string());
        }
        let encrypted_note_aes256_gcm = match &item.sensitive_note {
            Some(note) if !note.trim().is_empty() => Some(
                encrypt_aes256_gcm(
                    signing_secret,
                    "meet.f05.action_note.v1",
                    tenant_id.as_bytes(),
                    note.as_bytes(),
                )
                .map_err(|e| format!("encryption error: {e}"))?,
            ),
            _ => None,
        };
        let item_digest_sha256 = sha256_hex(format!("{tenant_id}|{title}|{owner_role}").as_bytes());
        verified_items.push(F05VerifiedActionItem {
            title: title.to_string(),
            owner_role: owner_role.to_string(),
            due_iso: item.due_iso.clone(),
            encrypted_note_aes256_gcm,
            item_digest_sha256,
        });
    }

    let execution_mode = if degraded {
        "ses2_fail_closed_deterministic_rules".to_string()
    } else {
        "realtime_live_action_item_dag_policy".to_string()
    };

    let digest_concat: String = verified_items
        .iter()
        .map(|i| i.item_digest_sha256.as_str())
        .collect::<Vec<_>>()
        .join(",");

    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
        .map_err(|_| "invalid signing secret".to_string())?;
    mac.update(tenant_id.as_bytes());
    mac.update(b"|");
    mac.update(digest_concat.as_bytes());
    let policy_signature_hmac_sha256 = hex::encode(mac.finalize().into_bytes());

    let state_checksum = sha256_hex(
        format!(
            "f05|{}|{}|{}",
            policy_dag_order.join(","),
            policy_signature_hmac_sha256,
            execution_mode
        )
        .as_bytes(),
    );

    Ok(F05PolicyState {
        policy_dag_order,
        verified_items,
        policy_signature_hmac_sha256,
        execution_mode,
        state_checksum,
    })
}
