#![allow(dead_code)]
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const APPROVED_SPDX_LICENSES: &[&str] = &["MIT", "Apache-2.0", "CC-BY-4.0"];

const QUARANTINED_PATTERNS: &[&str] = &[
    "nc",
    "non-commercial",
    "noncommercial",
    "gpl",
    "agpl",
    "lgpl",
    "cc-by-nc",
    "moonshine-base-de",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F79Input {
    pub model_name: String,
    pub license_spdx: String,
    pub cost_usd_per_audio_hr: f64,
    pub revenue_usd_per_audio_hr: f64,
    pub commercial_audit_verified: bool,
    pub wer_benchmark_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F79ModelEconomicsState {
    pub model_name: String,
    pub license_spdx: String,
    pub commercial_safe: bool,
    pub gross_margin_pct: f64,
    pub unit_economics_healthy: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f79_model_economics(
    input: &F79Input,
    degraded: bool,
) -> Result<F79ModelEconomicsState, String> {
    let model_name = input.model_name.trim();
    if model_name.is_empty() {
        return Err("model_name must not be empty".to_string());
    }
    if !input.commercial_audit_verified {
        return Err("fail closed: commercial weight license audit must be verified".to_string());
    }
    let license_trimmed = input.license_spdx.trim();
    let combined_lower = format!(
        "{}|{}",
        model_name.to_ascii_lowercase(),
        license_trimmed.to_ascii_lowercase()
    );
    for blocked in QUARANTINED_PATTERNS {
        if combined_lower.contains(blocked) {
            return Err(format!(
                "fail closed: quarantined non-commercial or copyleft model/license pattern '{blocked}'"
            ));
        }
    }
    if !APPROVED_SPDX_LICENSES
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(license_trimmed))
    {
        return Err(format!(
            "fail closed: unsupported SPDX license '{license_trimmed}'; allowed: MIT, Apache-2.0, CC-BY-4.0"
        ));
    }
    if !input.cost_usd_per_audio_hr.is_finite() || input.cost_usd_per_audio_hr < 0.0 {
        return Err("cost_usd_per_audio_hr must be finite and >= 0.0".to_string());
    }
    if !input.revenue_usd_per_audio_hr.is_finite() || input.revenue_usd_per_audio_hr <= 0.0 {
        return Err("revenue_usd_per_audio_hr must be finite and > 0.0".to_string());
    }
    if !input.wer_benchmark_pct.is_finite() || !(0.0..=100.0).contains(&input.wer_benchmark_pct) {
        return Err("wer_benchmark_pct must be between 0.0 and 100.0".to_string());
    }

    let raw_margin = ((input.revenue_usd_per_audio_hr - input.cost_usd_per_audio_hr)
        / input.revenue_usd_per_audio_hr)
        * 100.0;
    let gross_margin_pct = (raw_margin * 100.0).round() / 100.0;
    let commercial_safe = true;
    let unit_economics_healthy =
        !degraded && gross_margin_pct >= 60.0 && input.wer_benchmark_pct <= 10.0;
    let execution_mode = if degraded {
        "static_audited_weight_matrix_only"
    } else {
        "live_open_weight_unit_economics_evaluator"
    }
    .to_string();

    let mut hasher = Sha256::new();
    let payload = format!(
        "{model_name}|{license_trimmed}|{commercial_safe}|{gross_margin_pct:.2}|{unit_economics_healthy}|{execution_mode}"
    );
    hasher.update(payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F79ModelEconomicsState {
        model_name: model_name.to_string(),
        license_spdx: license_trimmed.to_string(),
        commercial_safe,
        gross_margin_pct,
        unit_economics_healthy,
        execution_mode,
        state_checksum,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F80Input {
    pub command_text: String,
    pub requires_approval_for_mutations: bool,
    pub mutation_approved: bool,
    pub requested_tools: Vec<String>,
    pub allowed_tools: Vec<String>,
    pub dry_run: bool,
    pub plan_latency_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F80AutonomousExecState {
    pub plan_digest_sha256: String,
    pub executed_tools: Vec<String>,
    pub mutation_gate_enforced: bool,
    pub dry_run: bool,
    pub latency_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn is_mutating_tool(tool: &str) -> bool {
    let lower = tool.to_ascii_lowercase();
    lower.contains("create")
        || lower.contains("update")
        || lower.contains("delete")
        || lower.contains("send")
        || lower.contains("write")
        || lower.contains("post")
        || lower.contains("remove")
}

pub fn evaluate_f80_autonomous_exec(
    input: &F80Input,
    degraded: bool,
) -> Result<F80AutonomousExecState, String> {
    let command = input.command_text.trim();
    if command.is_empty() {
        return Err("command_text must not be empty".to_string());
    }
    if !input.requires_approval_for_mutations {
        return Err(
            "fail closed: requires_approval_for_mutations must be true for autonomous execution"
                .to_string(),
        );
    }
    if input.requested_tools.is_empty() {
        return Err("requested_tools must contain at least one tool".to_string());
    }
    if input.allowed_tools.is_empty() {
        return Err("allowed_tools whitelist must not be empty".to_string());
    }

    let mut normalized_requested = Vec::with_capacity(input.requested_tools.len());
    let mut has_mutation = false;
    for raw_tool in &input.requested_tools {
        let tool = raw_tool.trim();
        if tool.is_empty() {
            return Err("requested_tools must not contain empty entries".to_string());
        }
        if !input
            .allowed_tools
            .iter()
            .any(|allowed| allowed.trim().eq_ignore_ascii_case(tool))
        {
            return Err(format!(
                "fail closed: requested tool '{tool}' is not in allowed_tools whitelist"
            ));
        }
        if is_mutating_tool(tool) {
            has_mutation = true;
        }
        normalized_requested.push(tool.to_string());
    }

    if has_mutation && !input.dry_run && !input.mutation_approved {
        return Err(
            "fail closed: mutating autonomous plan requires explicit human mutation_approved=true or dry_run=true"
                .to_string(),
        );
    }

    let mut plan_hasher = Sha256::new();
    let plan_repr = format!("{}|{}", command, normalized_requested.join(","));
    plan_hasher.update(plan_repr.as_bytes());
    let plan_digest_sha256 = hex::encode(plan_hasher.finalize());

    let effective_dry_run = input.dry_run || degraded;
    let latency_sla_met = !degraded && input.plan_latency_ms < 500;
    let execution_mode = if degraded {
        "degraded_dry_run_planner_only"
    } else if effective_dry_run {
        "guarded_dry_run_plan"
    } else {
        "guarded_autonomous_nl_executor"
    }
    .to_string();

    let mut hasher = Sha256::new();
    let payload =
        format!("{plan_digest_sha256}|{effective_dry_run}|{latency_sla_met}|{execution_mode}");
    hasher.update(payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F80AutonomousExecState {
        plan_digest_sha256,
        executed_tools: normalized_requested,
        mutation_gate_enforced: true,
        dry_run: effective_dry_run,
        latency_sla_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f79_approves_commercial_safe_model_and_computes_margin() {
        let input = F79Input {
            model_name: "Whisper-large-v3-turbo".to_string(),
            license_spdx: "MIT".to_string(),
            cost_usd_per_audio_hr: 0.018,
            revenue_usd_per_audio_hr: 0.12,
            commercial_audit_verified: true,
            wer_benchmark_pct: 4.1,
        };
        let state = evaluate_f79_model_economics(&input, false).expect("valid commercial model");
        assert!(state.commercial_safe);
        assert_eq!(state.gross_margin_pct, 85.0);
        assert!(state.unit_economics_healthy);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn f79_blocks_quarantined_non_commercial_license() {
        let input = F79Input {
            model_name: "moonshine-base-de".to_string(),
            license_spdx: "CC-BY-NC-4.0".to_string(),
            cost_usd_per_audio_hr: 0.01,
            revenue_usd_per_audio_hr: 0.10,
            commercial_audit_verified: true,
            wer_benchmark_pct: 5.0,
        };
        let err = evaluate_f79_model_economics(&input, false).unwrap_err();
        assert!(err.contains("quarantined"));
    }

    #[test]
    fn f80_executes_approved_whitelisted_plan() {
        let input = F80Input {
            command_text: "Create engineering follow-up tasks from sprint review".to_string(),
            requires_approval_for_mutations: true,
            mutation_approved: true,
            requested_tools: vec!["tasks.create".to_string(), "notes.summarize".to_string()],
            allowed_tools: vec![
                "tasks.create".to_string(),
                "notes.summarize".to_string(),
                "calendar.read".to_string(),
            ],
            dry_run: false,
            plan_latency_ms: 180,
        };
        let state = evaluate_f80_autonomous_exec(&input, false).expect("valid autonomous plan");
        assert!(state.mutation_gate_enforced);
        assert!(!state.dry_run);
        assert!(state.latency_sla_met);
        assert_eq!(state.plan_digest_sha256.len(), 64);
    }

    #[test]
    fn f80_blocks_unapproved_mutation_when_not_dry_run() {
        let input = F80Input {
            command_text: "Delete archived meeting notes".to_string(),
            requires_approval_for_mutations: true,
            mutation_approved: false,
            requested_tools: vec!["notes.delete".to_string()],
            allowed_tools: vec!["notes.delete".to_string()],
            dry_run: false,
            plan_latency_ms: 90,
        };
        let err = evaluate_f80_autonomous_exec(&input, false).unwrap_err();
        assert!(err.contains("mutation_approved=true"));
    }

    #[test]
    fn f80_blocks_unlisted_tool() {
        let input = F80Input {
            command_text: "Run arbitrary shell".to_string(),
            requires_approval_for_mutations: true,
            mutation_approved: true,
            requested_tools: vec!["shell.exec".to_string()],
            allowed_tools: vec!["notes.summarize".to_string()],
            dry_run: false,
            plan_latency_ms: 50,
        };
        let err = evaluate_f80_autonomous_exec(&input, false).unwrap_err();
        assert!(err.contains("whitelist"));
    }
}
