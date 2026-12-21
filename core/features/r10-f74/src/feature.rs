#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};

/// Feature R10-F74 — Real-Time Compliance & Risk-Phrase Alerts
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F74Input {
    pub immutable_worm_log: bool,
    pub context_window_verified: bool,
    pub alert_latency_ms: u32,
    pub violation_recall_pct: f64,
    pub transcript_excerpt: String,
    pub risk_phrases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F74ComplianceAlertState {
    pub matched_phrases: Vec<String>,
    pub risk_triggered: bool,
    pub latency_sla_met: bool,
    pub recall_sla_met: bool,
    pub worm_log_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f74_compliance_alerts(
    input: &F74Input,
    degraded: bool,
) -> Result<F74ComplianceAlertState, String> {
    if !input.immutable_worm_log {
        return Err("immutable_worm_log must be true for compliance alerts".to_string());
    }
    if !input.context_window_verified {
        return Err("context_window_verified must be true to prevent false alarms".to_string());
    }
    if input.transcript_excerpt.trim().is_empty() {
        return Err("transcript_excerpt must be non-empty".to_string());
    }
    if input.risk_phrases.is_empty() || input.risk_phrases.iter().any(|p| p.trim().is_empty()) {
        return Err("risk_phrases must be non-empty with non-blank entries".to_string());
    }
    if !input.violation_recall_pct.is_finite()
        || !(0.0..=100.0).contains(&input.violation_recall_pct)
    {
        return Err("violation_recall_pct must be within [0.0, 100.0]".to_string());
    }

    let haystack = input.transcript_excerpt.to_ascii_lowercase();
    let matched_phrases: Vec<String> = input
        .risk_phrases
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| haystack.contains(&p.to_ascii_lowercase()))
        .collect();

    let risk_triggered = !matched_phrases.is_empty();
    let latency_sla_met = !degraded && input.alert_latency_ms < 500;
    let recall_sla_met = !degraded && input.violation_recall_pct >= 98.0;
    let execution_mode = if degraded {
        "ses2_aho_corasick_exact_match_only".to_string()
    } else {
        "rust_aho_corasick_r38_context_verifier".to_string()
    };

    let worm_log_digest_sha256 = sha256_hex(
        format!(
            "worm|{}|matched:{}",
            input.transcript_excerpt.trim(),
            matched_phrases.join(",")
        )
        .as_bytes(),
    );
    let state_checksum = sha256_hex(
        format!(
            "f74|trig:{risk_triggered}|lat:{}|recall:{:.2}|{worm_log_digest_sha256}|{execution_mode}",
            input.alert_latency_ms, input.violation_recall_pct
        )
        .as_bytes(),
    );

    Ok(F74ComplianceAlertState {
        matched_phrases,
        risk_triggered,
        latency_sla_met,
        recall_sla_met,
        worm_log_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F75 — 1000x-RT Batch S3/GCS Archive Transcriber
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F75Input {
    pub regional_storage_pinned: bool,
    pub chunk_checkpointing_enabled: bool,
    pub storage_region: String,
    pub audio_hours: f64,
    pub wall_clock_hours: f64,
    pub cogs_usd_per_hr: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F75BatchArchiveState {
    pub storage_region: String,
    pub realtime_factor: f64,
    pub throughput_sla_met: bool,
    pub cogs_target_met: bool,
    pub spot_preemption_safe: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f75_batch_archive(
    input: &F75Input,
    degraded: bool,
) -> Result<F75BatchArchiveState, String> {
    if !input.regional_storage_pinned {
        return Err("regional_storage_pinned must be true for archive transcription".to_string());
    }
    if !input.chunk_checkpointing_enabled {
        return Err(
            "chunk_checkpointing_enabled must be true for spot preemption safety".to_string(),
        );
    }
    let storage_region = input.storage_region.trim().to_string();
    if storage_region.is_empty() || storage_region.len() > 32 {
        return Err("storage_region must be non-empty and <= 32 chars".to_string());
    }
    if !input.audio_hours.is_finite() || input.audio_hours <= 0.0 {
        return Err("audio_hours must be > 0.0".to_string());
    }
    if !input.wall_clock_hours.is_finite() || input.wall_clock_hours <= 0.0 {
        return Err("wall_clock_hours must be > 0.0".to_string());
    }
    if !input.cogs_usd_per_hr.is_finite() || input.cogs_usd_per_hr < 0.0 {
        return Err("cogs_usd_per_hr must be >= 0.0".to_string());
    }

    let realtime_factor = input.audio_hours / input.wall_clock_hours;
    let throughput_sla_met = !degraded && realtime_factor >= 1000.0;
    let cogs_target_met = !degraded && input.cogs_usd_per_hr < 0.08;
    let execution_mode = if degraded {
        "ses2_on_demand_cpu_checkpoint_queue".to_string()
    } else {
        "k8s_gpu_spot_workers_parquet_output".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f75|{storage_region}|rtf:{realtime_factor:.1}|cogs:{:.4}|{execution_mode}",
            input.cogs_usd_per_hr
        )
        .as_bytes(),
    );

    Ok(F75BatchArchiveState {
        storage_region,
        realtime_factor,
        throughput_sla_met,
        cogs_target_met,
        spot_preemption_safe: input.chunk_checkpointing_enabled,
        execution_mode,
        state_checksum,
    })
}
