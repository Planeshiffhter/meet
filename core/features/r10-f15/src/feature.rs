#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Feature R10-F14 — R24 Hybrid Lexical-Vector Search Adapter
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F14Candidate {
    pub doc_id: String,
    pub bm25_score: f64,
    pub quantized_vec: Vec<i8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F14Input {
    pub index_name: String,
    pub sync_watermark: u64,
    pub query_quantized_vec: Vec<i8>,
    pub candidates: Vec<F14Candidate>,
    #[serde(default = "default_rrf_k")]
    pub rrf_k: u32,
}

fn default_rrf_k() -> u32 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F14RankedResult {
    pub doc_id: String,
    pub rrf_score: f64,
    pub bm25_score: f64,
    pub ann_dot_score: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F14SearchAdapterState {
    pub index_name: String,
    pub sync_watermark: u64,
    pub results: Vec<F14RankedResult>,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f14_hybrid_adapter(
    input: &F14Input,
    degraded: bool,
) -> Result<F14SearchAdapterState, String> {
    if input.index_name.trim().is_empty() {
        return Err("index_name must be non-empty".to_string());
    }
    if input.candidates.is_empty() {
        return Err("candidates must be non-empty".to_string());
    }
    if input.rrf_k == 0 || input.rrf_k > 1000 {
        return Err("rrf_k must be in 1..=1000".to_string());
    }
    if !degraded && input.query_quantized_vec.is_empty() {
        return Err("query_quantized_vec must be non-empty in nominal mode".to_string());
    }

    let mut bm25_order: Vec<(usize, f64)> = Vec::with_capacity(input.candidates.len());
    let mut ann_order: Vec<(usize, i64)> = Vec::with_capacity(input.candidates.len());

    for (idx, c) in input.candidates.iter().enumerate() {
        if c.doc_id.trim().is_empty() || !c.bm25_score.is_finite() || c.bm25_score < 0.0 {
            return Err("invalid candidate doc_id or bm25_score".to_string());
        }
        bm25_order.push((idx, c.bm25_score));
        let dot = if degraded {
            0
        } else {
            if c.quantized_vec.len() != input.query_quantized_vec.len() {
                return Err("quantized_vec dimension mismatch".to_string());
            }
            c.quantized_vec
                .iter()
                .zip(input.query_quantized_vec.iter())
                .map(|(&a, &b)| i64::from(a) * i64::from(b))
                .sum()
        };
        ann_order.push((idx, dot));
    }

    bm25_order.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                input.candidates[a.0]
                    .doc_id
                    .cmp(&input.candidates[b.0].doc_id)
            })
    });
    ann_order.sort_by(|a, b| {
        b.1.cmp(&a.1).then_with(|| {
            input.candidates[a.0]
                .doc_id
                .cmp(&input.candidates[b.0].doc_id)
        })
    });

    let mut bm25_rank = vec![0usize; input.candidates.len()];
    for (rank, (idx, _)) in bm25_order.iter().enumerate() {
        bm25_rank[*idx] = rank + 1;
    }
    let mut ann_rank = vec![0usize; input.candidates.len()];
    for (rank, (idx, _)) in ann_order.iter().enumerate() {
        ann_rank[*idx] = rank + 1;
    }

    let k = f64::from(input.rrf_k);
    let mut results: Vec<F14RankedResult> = input
        .candidates
        .iter()
        .enumerate()
        .map(|(idx, c)| {
            let dot = ann_order
                .iter()
                .find(|(i, _)| *i == idx)
                .map(|(_, d)| *d)
                .unwrap_or(0);
            let rrf_score = if degraded {
                1.0 / (k + bm25_rank[idx] as f64)
            } else {
                1.0 / (k + bm25_rank[idx] as f64) + 1.0 / (k + ann_rank[idx] as f64)
            };
            F14RankedResult {
                doc_id: c.doc_id.clone(),
                rrf_score,
                bm25_score: c.bm25_score,
                ann_dot_score: dot,
            }
        })
        .collect();

    results.sort_by(|a, b| {
        b.rrf_score
            .partial_cmp(&a.rrf_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.doc_id.cmp(&b.doc_id))
    });

    let execution_mode = if degraded {
        "ses2_bm25_only_fallback".to_string()
    } else {
        "r24_bm25_quantized_ann_rrf".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f14|{}|{}|{}|{}",
            input.index_name,
            input.sync_watermark,
            results.len(),
            execution_mode
        )
        .as_bytes(),
    );

    Ok(F14SearchAdapterState {
        index_name: input.index_name.clone(),
        sync_watermark: input.sync_watermark,
        results,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F15 — Automated Contract, Load & Regression CI Suite
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F15Input {
    pub suite_name: String,
    pub baseline_contract_fields: BTreeMap<String, String>,
    pub candidate_contract_fields: BTreeMap<String, String>,
    pub observed_p95_ms: u32,
    pub max_allowed_p95_ms: u32,
    pub idor_fuzz_passed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F15CiSnapshotState {
    pub suite_name: String,
    pub gate_passed: bool,
    pub breaking_drifts: Vec<String>,
    pub latency_regression: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f15_ci_suite(
    input: &F15Input,
    degraded: bool,
) -> Result<F15CiSnapshotState, String> {
    if input.suite_name.trim().is_empty() {
        return Err("suite_name must be non-empty".to_string());
    }
    if input.max_allowed_p95_ms == 0 {
        return Err("max_allowed_p95_ms must be > 0".to_string());
    }

    let mut breaking_drifts = Vec::new();
    for (field, base_type) in &input.baseline_contract_fields {
        match input.candidate_contract_fields.get(field) {
            None => breaking_drifts.push(format!("removed_field:{field}")),
            Some(cand_type) if cand_type != base_type => {
                breaking_drifts.push(format!("type_changed:{field}:{base_type}->{cand_type}"));
            }
            _ => {}
        }
    }

    let latency_regression = !degraded && input.observed_p95_ms > input.max_allowed_p95_ms;
    let gate_passed = breaking_drifts.is_empty() && !latency_regression && input.idor_fuzz_passed;

    let execution_mode = if degraded {
        "ses2_contract_only_gate".to_string()
    } else {
        "core_contract_load_idor_ci_suite".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f15|{}|{}|{}|{}",
            input.suite_name,
            gate_passed,
            breaking_drifts.join(","),
            execution_mode
        )
        .as_bytes(),
    );

    Ok(F15CiSnapshotState {
        suite_name: input.suite_name.clone(),
        gate_passed,
        breaking_drifts,
        latency_regression,
        execution_mode,
        state_checksum,
    })
}
