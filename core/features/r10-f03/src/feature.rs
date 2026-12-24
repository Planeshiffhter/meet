use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const VALID_ACCELERATORS: &[&str] = &["metal", "cuda", "vulkan", "cpu"];
const VALID_QUANTIZATIONS: &[&str] = &["q4_0", "q5_1", "q8_0", "fp16", "int4"];
const NORMAL_EXECUTION_MODE: &str = "offline_whisper_parakeet_v3";
const DEGRADED_EXECUTION_MODE: &str = "ses2_cpu_int4_fallback";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F03DeltaOp {
    pub node_id: String,
    pub lamport_ts: u64,
    pub segment_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F03Input {
    pub accelerator: String,
    pub quantization: String,
    pub ops: Vec<F03DeltaOp>,
    #[serde(default)]
    pub compact_snapshot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F03ReconciledState {
    pub accelerator: String,
    pub quantization: String,
    pub merged_segments: BTreeMap<String, String>,
    pub max_lamport_ts: u64,
    pub compacted: bool,
    pub execution_mode: String,
    pub snapshot_checksum: String,
}

fn compute_snapshot_checksum(
    accelerator: &str,
    quantization: &str,
    execution_mode: &str,
    max_lamport_ts: u64,
    merged_segments: &BTreeMap<String, String>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update((accelerator.len() as u64).to_be_bytes());
    hasher.update(accelerator.as_bytes());
    hasher.update((quantization.len() as u64).to_be_bytes());
    hasher.update(quantization.as_bytes());
    hasher.update((execution_mode.len() as u64).to_be_bytes());
    hasher.update(execution_mode.as_bytes());
    hasher.update(max_lamport_ts.to_be_bytes());
    hasher.update((merged_segments.len() as u64).to_be_bytes());
    for (segment_id, text) in merged_segments {
        hasher.update((segment_id.len() as u64).to_be_bytes());
        hasher.update(segment_id.as_bytes());
        hasher.update((text.len() as u64).to_be_bytes());
        hasher.update(text.as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub fn reconcile_f03_deltas(
    input: &F03Input,
    degraded: bool,
) -> Result<F03ReconciledState, String> {
    let accelerator = input.accelerator.trim().to_ascii_lowercase();
    if !VALID_ACCELERATORS.contains(&accelerator.as_str()) {
        return Err(format!(
            "unsupported accelerator '{}'; expected one of: metal, cuda, vulkan, cpu",
            input.accelerator
        ));
    }

    let quantization = input.quantization.trim().to_ascii_lowercase();
    if !VALID_QUANTIZATIONS.contains(&quantization.as_str()) {
        return Err(format!(
            "unsupported quantization '{}'; expected one of: q4_0, q5_1, q8_0, fp16, int4",
            input.quantization
        ));
    }

    if input.ops.is_empty() {
        return Err("ops must not be empty".to_string());
    }

    let mut winners: BTreeMap<&str, (u64, &str, &str)> = BTreeMap::new();
    let mut max_lamport_ts = 0_u64;

    for op in &input.ops {
        if op.node_id.trim().is_empty() {
            return Err("operation node_id must not be empty".to_string());
        }
        if op.segment_id.trim().is_empty() {
            return Err("operation segment_id must not be empty".to_string());
        }

        if op.lamport_ts > max_lamport_ts {
            max_lamport_ts = op.lamport_ts;
        }

        let candidate = (op.lamport_ts, op.node_id.as_str(), op.text.as_str());
        match winners.get(op.segment_id.as_str()) {
            Some(&(cur_ts, cur_node, _)) if (candidate.0, candidate.1) <= (cur_ts, cur_node) => {}
            _ => {
                winners.insert(op.segment_id.as_str(), candidate);
            }
        }
    }

    let merged_segments: BTreeMap<String, String> = winners
        .into_iter()
        .map(|(segment_id, (_, _, text))| (segment_id.to_string(), text.to_string()))
        .collect();

    let execution_mode = if degraded {
        DEGRADED_EXECUTION_MODE
    } else {
        NORMAL_EXECUTION_MODE
    }
    .to_string();

    let snapshot_checksum = compute_snapshot_checksum(
        &accelerator,
        &quantization,
        &execution_mode,
        max_lamport_ts,
        &merged_segments,
    );

    Ok(F03ReconciledState {
        accelerator,
        quantization,
        merged_segments,
        max_lamport_ts,
        compacted: input.compact_snapshot,
        execution_mode,
        snapshot_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_independent_lamport_reconciliation() {
        let op_a = F03DeltaOp {
            node_id: "node-a".to_string(),
            lamport_ts: 10,
            segment_id: "seg-1".to_string(),
            text: "from node-a".to_string(),
        };
        let op_b = F03DeltaOp {
            node_id: "node-b".to_string(),
            lamport_ts: 10,
            segment_id: "seg-1".to_string(),
            text: "from node-b".to_string(),
        };
        let op_c = F03DeltaOp {
            node_id: "node-a".to_string(),
            lamport_ts: 12,
            segment_id: "seg-2".to_string(),
            text: "newer segment".to_string(),
        };
        let op_d = F03DeltaOp {
            node_id: "node-z".to_string(),
            lamport_ts: 8,
            segment_id: "seg-2".to_string(),
            text: "older segment".to_string(),
        };

        let input_forward = F03Input {
            accelerator: "Metal".to_string(),
            quantization: "Q4_0".to_string(),
            ops: vec![op_a.clone(), op_b.clone(), op_c.clone(), op_d.clone()],
            compact_snapshot: true,
        };
        let input_reverse = F03Input {
            accelerator: "metal".to_string(),
            quantization: "q4_0".to_string(),
            ops: vec![op_d, op_c, op_b, op_a],
            compact_snapshot: true,
        };

        let state_forward = reconcile_f03_deltas(&input_forward, false).unwrap();
        let state_reverse = reconcile_f03_deltas(&input_reverse, false).unwrap();

        assert_eq!(state_forward, state_reverse);
        assert_eq!(state_forward.accelerator, "metal");
        assert_eq!(state_forward.quantization, "q4_0");
        assert_eq!(state_forward.max_lamport_ts, 12);
        assert!(state_forward.compacted);
        assert_eq!(
            state_forward
                .merged_segments
                .get("seg-1")
                .map(String::as_str),
            Some("from node-b")
        );
        assert_eq!(
            state_forward
                .merged_segments
                .get("seg-2")
                .map(String::as_str),
            Some("newer segment")
        );
        assert_eq!(state_forward.snapshot_checksum.len(), 64);
    }

    #[test]
    fn rejects_invalid_accelerator_and_quantization() {
        let valid_op = F03DeltaOp {
            node_id: "node-1".to_string(),
            lamport_ts: 1,
            segment_id: "seg-0".to_string(),
            text: "hello".to_string(),
        };

        let bad_accel = F03Input {
            accelerator: "tpu".to_string(),
            quantization: "fp16".to_string(),
            ops: vec![valid_op.clone()],
            compact_snapshot: false,
        };
        assert!(reconcile_f03_deltas(&bad_accel, false).is_err());

        let bad_quant = F03Input {
            accelerator: "cuda".to_string(),
            quantization: "fp32".to_string(),
            ops: vec![valid_op],
            compact_snapshot: false,
        };
        assert!(reconcile_f03_deltas(&bad_quant, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_cpu_int4_fallback() {
        let input = F03Input {
            accelerator: "vulkan".to_string(),
            quantization: "q8_0".to_string(),
            ops: vec![F03DeltaOp {
                node_id: "edge-1".to_string(),
                lamport_ts: 5,
                segment_id: "seg-9".to_string(),
                text: "offline transcript".to_string(),
            }],
            compact_snapshot: false,
        };

        let normal = reconcile_f03_deltas(&input, false).unwrap();
        let degraded = reconcile_f03_deltas(&input, true).unwrap();

        assert_eq!(normal.execution_mode, "offline_whisper_parakeet_v3");
        assert_eq!(degraded.execution_mode, "ses2_cpu_int4_fallback");
        assert_ne!(normal.snapshot_checksum, degraded.snapshot_checksum);
    }
}
