#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Feature R10-F54 — Clinical & Medical Dictation Vocabulary Mode
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F54Input {
    pub snomed_terms: Vec<String>,
    pub soap_section: String,
    pub medical_wer_pct: f64,
    pub hipaa_local_or_zdr: bool,
    pub rxnorm_sync_month: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F54ClinicalState {
    pub normalized_terms: Vec<String>,
    pub soap_section: String,
    pub medical_wer_sla_met: bool,
    pub hipaa_compliant: bool,
    pub rxnorm_sync_month: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f54_clinical_dictation(
    input: &F54Input,
    degraded: bool,
) -> Result<F54ClinicalState, String> {
    if !input.hipaa_local_or_zdr {
        return Err(
            "hipaa_local_or_zdr must be true for clinical dictation vocabulary mode".to_string(),
        );
    }
    let section = input.soap_section.trim().to_ascii_lowercase();
    if !matches!(
        section.as_str(),
        "subjective" | "objective" | "assessment" | "plan"
    ) {
        return Err("soap_section must be subjective, objective, assessment, or plan".to_string());
    }
    if !input.medical_wer_pct.is_finite() || !(0.0..=100.0).contains(&input.medical_wer_pct) {
        return Err("medical_wer_pct must be within 0.0..=100.0".to_string());
    }
    let sync_month = input.rxnorm_sync_month.trim().to_string();
    if sync_month.len() != 7 || sync_month.as_bytes()[4] != b'-' {
        return Err("rxnorm_sync_month must follow YYYY-MM format".to_string());
    }

    let mut terms = BTreeSet::new();
    for raw in &input.snomed_terms {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            terms.insert(trimmed.to_string());
        }
    }
    if terms.is_empty() {
        return Err("snomed_terms must contain at least one clinical term".to_string());
    }

    let normalized_terms: Vec<String> = terms.into_iter().collect();
    let medical_wer_sla_met = !degraded && input.medical_wer_pct < 4.0;
    let execution_mode = if degraded {
        "ses2_base_vocabulary_fallback".to_string()
    } else {
        "onnx_medical_lora_snomed_trie".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f54|{}|{section}|{sync_month}|{medical_wer_sla_met}|{execution_mode}",
            normalized_terms.join(",")
        )
        .as_bytes(),
    );

    Ok(F54ClinicalState {
        normalized_terms,
        soap_section: section,
        medical_wer_sla_met,
        hipaa_compliant: true,
        rxnorm_sync_month: sync_month,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F55 — Cross-Meeting Memory & Unresolved Tracker
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedCarryOverItem {
    pub item_id: String,
    pub summary: String,
    pub resolved_in_transcript: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F55Input {
    pub workspace_scope: String,
    pub tracked_items: Vec<TrackedCarryOverItem>,
    pub query_latency_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F55MemoryState {
    pub workspace_scope: String,
    pub open_count: usize,
    pub auto_closed_count: usize,
    pub query_sla_met: bool,
    pub memory_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f55_cross_meeting_memory(
    input: &F55Input,
    degraded: bool,
) -> Result<F55MemoryState, String> {
    let scope = input.workspace_scope.trim().to_string();
    if scope.is_empty() {
        return Err("workspace_scope cannot be empty".to_string());
    }
    if input.tracked_items.is_empty() {
        return Err("tracked_items must contain at least one item".to_string());
    }
    if input.query_latency_ms == 0 || input.query_latency_ms > 30_000 {
        return Err("query_latency_ms must be between 1 and 30000".to_string());
    }

    let mut open_count = 0_usize;
    let mut auto_closed_count = 0_usize;
    let mut canonical = String::new();
    for item in &input.tracked_items {
        if item.item_id.trim().is_empty() || item.summary.trim().is_empty() {
            return Err("tracked item_id and summary cannot be empty".to_string());
        }
        if item.resolved_in_transcript {
            auto_closed_count += 1;
        } else {
            open_count += 1;
        }
        canonical.push_str(&format!(
            "{}:{}|",
            item.item_id.trim(),
            item.resolved_in_transcript
        ));
    }

    let query_sla_met = !degraded && input.query_latency_ms < 300;
    let execution_mode = if degraded {
        "ses2_single_meeting_cache_fallback".to_string()
    } else {
        "r24_hybrid_index_meeting_graph".to_string()
    };

    let memory_digest_sha256 = sha256_hex(canonical.as_bytes());
    let state_checksum = sha256_hex(
        format!(
            "f55|{scope}|{memory_digest_sha256}|{open_count}|{auto_closed_count}|{query_sla_met}|{execution_mode}"
        )
        .as_bytes(),
    );

    Ok(F55MemoryState {
        workspace_scope: scope,
        open_count,
        auto_closed_count,
        query_sla_met,
        memory_digest_sha256,
        execution_mode,
        state_checksum,
    })
}
