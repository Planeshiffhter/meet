#![allow(dead_code)]
use crate::resilience::{sha256_hex, validate_dag_acyclic};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Feature R10-F09 — R22 Authzed ReBAC & Tenant Isolation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F09RebacTuple {
    pub subject: String,
    pub relation: String,
    pub object: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F09Input {
    pub relation_hierarchy_edges: Vec<(String, String)>,
    pub tuples: Vec<F09RebacTuple>,
    pub check_subject: String,
    pub check_relation: String,
    pub check_object: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F09RebacState {
    pub allowed: bool,
    pub relation_dag_order: Vec<String>,
    pub matched_relations: Vec<String>,
    pub outbox_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f09_rebac(
    input: &F09Input,
    tenant_id: &str,
    degraded: bool,
) -> Result<F09RebacState, String> {
    if input.check_subject.trim().is_empty()
        || input.check_relation.trim().is_empty()
        || input.check_object.trim().is_empty()
    {
        return Err("check_subject, check_relation, and check_object are required".to_string());
    }
    // Enforce fail-closed tenant prefix boundary on object identifiers
    let expected_prefix = format!("{tenant_id}:");
    if !input.check_object.starts_with(&expected_prefix) {
        return Err(format!(
            "cross-tenant ReBAC object rejected: object must be scoped under '{expected_prefix}'"
        ));
    }
    let relation_dag_order = validate_dag_acyclic(&input.relation_hierarchy_edges)?;

    // Build transitive implication map: if edge (parent -> child), holding parent implies child
    let mut implies: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (parent, child) in &input.relation_hierarchy_edges {
        implies
            .entry(parent.trim().to_string())
            .or_default()
            .insert(child.trim().to_string());
    }

    let mut direct_relations: BTreeSet<String> = BTreeSet::new();
    for t in &input.tuples {
        if !t.object.starts_with(&expected_prefix) {
            return Err("cross-tenant tuple rejected in ReBAC evaluation".to_string());
        }
        if t.subject == input.check_subject && t.object == input.check_object {
            direct_relations.insert(t.relation.clone());
        }
    }

    let mut effective: BTreeSet<String> = direct_relations.clone();
    if !degraded {
        let mut stack: Vec<String> = direct_relations.into_iter().collect();
        while let Some(rel) = stack.pop() {
            if let Some(children) = implies.get(&rel) {
                for ch in children {
                    if effective.insert(ch.clone()) {
                        stack.push(ch.clone());
                    }
                }
            }
        }
    }

    let allowed = effective.contains(&input.check_relation);
    let matched_relations: Vec<String> = effective.into_iter().collect();
    let execution_mode = if degraded {
        "ses2_direct_tuple_fail_closed".to_string()
    } else {
        "r22_authzed_rebac_graph".to_string()
    };

    let outbox_digest_sha256 = sha256_hex(
        format!(
            "{tenant_id}|{}|{}|{}|{}",
            input.check_subject, input.check_relation, input.check_object, allowed
        )
        .as_bytes(),
    );
    let state_checksum = sha256_hex(
        format!(
            "f09|{}|{}|{}",
            outbox_digest_sha256,
            matched_relations.join(","),
            execution_mode
        )
        .as_bytes(),
    );

    Ok(F09RebacState {
        allowed,
        relation_dag_order,
        matched_relations,
        outbox_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F10 — R38 Unified AI Router & DLP Guardrails
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F10CandidateModel {
    pub model_id: String,
    pub cost_per_1k_usd: f64,
    pub p99_latency_ms: u32,
    pub quality_score: f64,
    pub local_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F10Input {
    pub prompt_text: String,
    pub max_cost_per_1k_usd: f64,
    pub max_latency_ms: u32,
    #[serde(default)]
    pub strict_dlp_block: bool,
    pub candidates: Vec<F10CandidateModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F10RoutingState {
    pub selected_model_id: String,
    pub sanitized_prompt: String,
    pub dlp_findings: Vec<String>,
    pub egress_blocked: bool,
    pub pareto_score: f64,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn scan_and_redact_dlp(text: &str) -> (String, Vec<String>) {
    let mut findings = Vec::new();
    let mut out_tokens = Vec::new();

    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| ",.;:!?()[]{}\"'".contains(c));
        if cleaned.contains('@') && cleaned.contains('.') && cleaned.len() >= 5 {
            findings.push("email_address".to_string());
            out_tokens.push("[REDACTED_EMAIL]".to_string());
        } else if cleaned.len() == 11
            && cleaned.as_bytes()[3] == b'-'
            && cleaned.as_bytes()[6] == b'-'
            && cleaned
                .bytes()
                .enumerate()
                .all(|(i, b)| i == 3 || i == 6 || b.is_ascii_digit())
        {
            findings.push("ssn".to_string());
            out_tokens.push("[REDACTED_SSN]".to_string());
        } else if cleaned.starts_with("sk-") || cleaned.starts_with("mk_live_") {
            findings.push("api_secret".to_string());
            out_tokens.push("[REDACTED_SECRET]".to_string());
        } else if cleaned.chars().filter(|c| c.is_ascii_digit()).count() >= 15
            && cleaned.chars().all(|c| c.is_ascii_digit() || c == '-')
        {
            findings.push("payment_card".to_string());
            out_tokens.push("[REDACTED_CARD]".to_string());
        } else {
            out_tokens.push(token.to_string());
        }
    }

    findings.sort();
    findings.dedup();
    (out_tokens.join(" "), findings)
}

pub fn evaluate_f10_ai_router(input: &F10Input, degraded: bool) -> Result<F10RoutingState, String> {
    if input.prompt_text.trim().is_empty() {
        return Err("prompt_text must be non-empty".to_string());
    }
    if input.candidates.is_empty() {
        return Err("at least one candidate model is required".to_string());
    }
    if !input.max_cost_per_1k_usd.is_finite() || input.max_cost_per_1k_usd < 0.0 {
        return Err("max_cost_per_1k_usd must be finite and >= 0".to_string());
    }

    let (sanitized_prompt, dlp_findings) = scan_and_redact_dlp(&input.prompt_text);
    let must_stay_local = degraded || !dlp_findings.is_empty();

    if input.strict_dlp_block && !dlp_findings.is_empty() {
        let state_checksum =
            sha256_hex(format!("f10|blocked|{}", dlp_findings.join(",")).as_bytes());
        return Ok(F10RoutingState {
            selected_model_id: "blocked_by_dlp".to_string(),
            sanitized_prompt,
            dlp_findings,
            egress_blocked: true,
            pareto_score: 0.0,
            execution_mode: "r38_dlp_fail_closed_block".to_string(),
            state_checksum,
        });
    }

    let mut best: Option<(&F10CandidateModel, f64)> = None;
    for c in &input.candidates {
        if c.model_id.trim().is_empty() {
            return Err("candidate model_id must be non-empty".to_string());
        }
        if must_stay_local && !c.local_only {
            continue;
        }
        if c.cost_per_1k_usd > input.max_cost_per_1k_usd || c.p99_latency_ms > input.max_latency_ms
        {
            continue;
        }
        let cost_norm = if input.max_cost_per_1k_usd > 0.0 {
            1.0 - (c.cost_per_1k_usd / input.max_cost_per_1k_usd).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let lat_norm = if input.max_latency_ms > 0 {
            1.0 - (f64::from(c.p99_latency_ms) / f64::from(input.max_latency_ms)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let score = 0.5 * c.quality_score.clamp(0.0, 1.0) + 0.3 * cost_norm + 0.2 * lat_norm;
        let is_better = match best {
            None => true,
            Some((_, best_score)) => score > best_score,
        };
        if is_better {
            best = Some((c, score));
        }
    }

    let (chosen, pareto_score) = best.ok_or_else(|| {
        "no candidate model satisfies budget, latency, and local/DLP constraints".to_string()
    })?;

    let execution_mode = if degraded {
        "ses2_local_only_router_fallback".to_string()
    } else if !dlp_findings.is_empty() {
        "r38_dlp_local_redacted_route".to_string()
    } else {
        "r38_pareto_unified_router".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f10|{}|{:.4}|{}|{}",
            chosen.model_id,
            pareto_score,
            dlp_findings.join(","),
            execution_mode
        )
        .as_bytes(),
    );

    Ok(F10RoutingState {
        selected_model_id: chosen.model_id.clone(),
        sanitized_prompt,
        dlp_findings,
        egress_blocked: false,
        pareto_score,
        execution_mode,
        state_checksum,
    })
}
