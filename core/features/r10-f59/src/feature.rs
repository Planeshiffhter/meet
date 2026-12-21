#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};

/// Feature R10-F59 — Legal Recording Consent & Audit Trail
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F59Input {
    pub jurisdiction: String,
    pub participants_total: u32,
    pub participants_consented: u32,
    pub auto_chat_notice_sent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F59ConsentState {
    pub jurisdiction: String,
    pub requires_all_party_consent: bool,
    pub recording_permitted: bool,
    pub consent_logged_100pct: bool,
    pub audit_trail_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f59_legal_consent(
    input: &F59Input,
    degraded: bool,
) -> Result<F59ConsentState, String> {
    let jurisdiction = input.jurisdiction.trim().to_ascii_uppercase();
    if jurisdiction.is_empty() {
        return Err("jurisdiction cannot be empty".to_string());
    }
    if input.participants_total == 0 {
        return Err("participants_total must be >= 1".to_string());
    }
    if input.participants_consented > input.participants_total {
        return Err("participants_consented cannot exceed participants_total".to_string());
    }

    let is_one_party = matches!(
        jurisdiction.as_str(),
        "US-NY" | "US-TX" | "US-NJ" | "US-CO" | "US-GA" | "US-NC" | "US-VA"
    );
    // Strict default: unknown or all-party US/EU locales require all-party consent
    let requires_all_party_consent = !is_one_party;
    let recording_permitted = if degraded {
        false
    } else if requires_all_party_consent {
        input.auto_chat_notice_sent && input.participants_consented == input.participants_total
    } else {
        input.participants_consented >= 1
    };

    let consent_logged_100pct = input.auto_chat_notice_sent || !requires_all_party_consent;
    let execution_mode = if degraded {
        "ses2_mandatory_manual_consent_gate".to_string()
    } else {
        "geo_rule_engine_auto_chat_notice".to_string()
    };

    let audit_trail_digest_sha256 = sha256_hex(
        format!(
            "consent|{jurisdiction}|{}/{}|notice:{}|permitted:{recording_permitted}",
            input.participants_consented, input.participants_total, input.auto_chat_notice_sent
        )
        .as_bytes(),
    );
    let state_checksum = sha256_hex(
        format!("f59|{audit_trail_digest_sha256}|{requires_all_party_consent}|{execution_mode}")
            .as_bytes(),
    );

    Ok(F59ConsentState {
        jurisdiction,
        requires_all_party_consent,
        recording_permitted,
        consent_logged_100pct,
        audit_trail_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F60 — Rust/WASM Browser Zero-Server ASR SDK
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F60Input {
    pub in_browser_only: bool,
    pub backend: String,
    pub rtf: f64,
    pub indexeddb_model_mb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F60WasmAsrState {
    pub backend: String,
    pub rtf_sla_met: bool,
    pub cache_budget_met: bool,
    pub zero_server_verified: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f60_wasm_asr(input: &F60Input, degraded: bool) -> Result<F60WasmAsrState, String> {
    if !input.in_browser_only {
        return Err("in_browser_only must be true for zero-server WASM ASR SDK".to_string());
    }
    let backend = input.backend.trim().to_ascii_lowercase();
    if !matches!(backend.as_str(), "webgpu" | "wasm_simd") {
        return Err("backend must be webgpu or wasm_simd".to_string());
    }
    if !input.rtf.is_finite() || input.rtf <= 0.0 || input.rtf > 10.0 {
        return Err("rtf must be within (0.0, 10.0]".to_string());
    }
    if !input.indexeddb_model_mb.is_finite()
        || input.indexeddb_model_mb <= 0.0
        || input.indexeddb_model_mb > 2048.0
    {
        return Err("indexeddb_model_mb must be within (0.0, 2048.0]".to_string());
    }

    let rtf_sla_met = !degraded && backend == "webgpu" && input.rtf < 0.3;
    let cache_budget_met = input.indexeddb_model_mb <= 75.0;
    let execution_mode = if degraded {
        "ses2_wasm_simd_cpu_fallback".to_string()
    } else {
        format!("rust_wasm_audioworklet_{backend}")
    };

    let state_checksum = sha256_hex(
        format!(
            "f60|{backend}|{:.3}|{:.1}|{rtf_sla_met}|{cache_budget_met}|{execution_mode}",
            input.rtf, input.indexeddb_model_mb
        )
        .as_bytes(),
    );

    Ok(F60WasmAsrState {
        backend,
        rtf_sla_met,
        cache_budget_met,
        zero_server_verified: true,
        execution_mode,
        state_checksum,
    })
}
