use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Maximum concurrent editors allowed per document under the R10-F22 SLA.
const MAX_CONCURRENT_EDITORS: usize = 25;

const EXECUTION_MODE_NORMAL: &str = "r11_yjs_crdt_ws_sync";
const EXECUTION_MODE_DEGRADED: &str = "ses2_single_editor_read_lock";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F22Input {
    pub doc_id: String,
    pub base_state_vector: BTreeMap<String, u64>,
    pub incoming_state_vector: BTreeMap<String, u64>,
    pub active_editors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F22CrdtState {
    pub doc_id: String,
    pub merged_state_vector: BTreeMap<String, u64>,
    pub active_editor_count: usize,
    pub delta_ops_applied: u64,
    pub vector_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

/// Evaluates Feature R10-F22 (R11 CRDT Multiplayer Co-Editing & Presence).
pub fn evaluate_f22_crdt(input: &F22Input, degraded: bool) -> Result<F22CrdtState, String> {
    if input.doc_id.trim().is_empty() {
        return Err("doc_id must not be empty".to_string());
    }

    let active_editor_count = input.active_editors.len();
    if active_editor_count > MAX_CONCURRENT_EDITORS {
        return Err(format!(
            "active_editors count {} exceeds SLA cap of {}",
            active_editor_count, MAX_CONCURRENT_EDITORS
        ));
    }

    let (merged_state_vector, delta_ops_applied, execution_mode) = if degraded {
        (
            input.base_state_vector.clone(),
            0_u64,
            EXECUTION_MODE_DEGRADED.to_string(),
        )
    } else {
        let mut merged = input.base_state_vector.clone();
        let mut delta = 0_u64;

        for (client_id, &incoming_clock) in &input.incoming_state_vector {
            let entry = merged.entry(client_id.clone()).or_insert(0);
            let prev = *entry;
            delta = delta.saturating_add(incoming_clock.saturating_sub(prev));
            *entry = (*entry).max(incoming_clock);
        }

        (merged, delta, EXECUTION_MODE_NORMAL.to_string())
    };

    let vector_digest_sha256 = compute_vector_digest_sha256(&merged_state_vector);
    let state_checksum = compute_state_checksum(
        &input.doc_id,
        &vector_digest_sha256,
        active_editor_count,
        delta_ops_applied,
        &execution_mode,
    );

    Ok(F22CrdtState {
        doc_id: input.doc_id.clone(),
        merged_state_vector,
        active_editor_count,
        delta_ops_applied,
        vector_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

fn compute_vector_digest_sha256(vector: &BTreeMap<String, u64>) -> String {
    let mut hasher = Sha256::new();
    for (client_id, clock) in vector {
        let id_bytes = client_id.as_bytes();
        hasher.update((id_bytes.len() as u64).to_be_bytes());
        hasher.update(id_bytes);
        hasher.update(clock.to_be_bytes());
    }
    hex::encode(hasher.finalize())
}

fn compute_state_checksum(
    doc_id: &str,
    vector_digest_sha256: &str,
    active_editor_count: usize,
    delta_ops_applied: u64,
    execution_mode: &str,
) -> String {
    let mut hasher = Sha256::new();
    for field in [doc_id, vector_digest_sha256, execution_mode] {
        let bytes = field.as_bytes();
        hasher.update((bytes.len() as u64).to_be_bytes());
        hasher.update(bytes);
    }
    hasher.update((active_editor_count as u64).to_be_bytes());
    hasher.update(delta_ops_applied.to_be_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commutative_state_vector_merge_and_delta_count() {
        let mut sv_a = BTreeMap::new();
        sv_a.insert("client-1".to_string(), 5);
        sv_a.insert("client-2".to_string(), 2);

        let mut sv_b = BTreeMap::new();
        sv_b.insert("client-1".to_string(), 3);
        sv_b.insert("client-2".to_string(), 6);
        sv_b.insert("client-3".to_string(), 4);

        let input_ab = F22Input {
            doc_id: "doc-crdt-01".to_string(),
            base_state_vector: sv_a.clone(),
            incoming_state_vector: sv_b.clone(),
            active_editors: vec!["alice".to_string(), "bob".to_string()],
        };
        let input_ba = F22Input {
            doc_id: "doc-crdt-01".to_string(),
            base_state_vector: sv_b,
            incoming_state_vector: sv_a,
            active_editors: vec!["alice".to_string(), "bob".to_string()],
        };

        let res_ab = evaluate_f22_crdt(&input_ab, false).expect("ab merge should succeed");
        let res_ba = evaluate_f22_crdt(&input_ba, false).expect("ba merge should succeed");

        let mut expected = BTreeMap::new();
        expected.insert("client-1".to_string(), 5);
        expected.insert("client-2".to_string(), 6);
        expected.insert("client-3".to_string(), 4);

        assert_eq!(res_ab.merged_state_vector, expected);
        assert_eq!(res_ba.merged_state_vector, expected);
        assert_eq!(res_ab.vector_digest_sha256, res_ba.vector_digest_sha256);
        assert_eq!(res_ab.delta_ops_applied, 8); // (6-2) + (4-0)
        assert_eq!(res_ba.delta_ops_applied, 2); // (5-3)
        assert_eq!(res_ab.active_editor_count, 2);
        assert_eq!(res_ab.execution_mode, EXECUTION_MODE_NORMAL);
    }

    #[test]
    fn rejects_more_than_25_active_editors() {
        let editors: Vec<String> = (0..26).map(|i| format!("editor-{i}")).collect();
        let input = F22Input {
            doc_id: "doc-crdt-cap".to_string(),
            base_state_vector: BTreeMap::new(),
            incoming_state_vector: BTreeMap::new(),
            active_editors: editors,
        };

        let err = evaluate_f22_crdt(&input, false).expect_err("should exceed SLA editor cap");
        assert!(err.contains("25"));
    }

    #[test]
    fn degraded_mode_keeps_base_vector_with_read_lock() {
        let mut base = BTreeMap::new();
        base.insert("client-1".to_string(), 10);

        let mut incoming = BTreeMap::new();
        incoming.insert("client-1".to_string(), 15);
        incoming.insert("client-2".to_string(), 3);

        let input = F22Input {
            doc_id: "doc-crdt-degraded".to_string(),
            base_state_vector: base.clone(),
            incoming_state_vector: incoming,
            active_editors: vec!["alice".to_string()],
        };

        let res = evaluate_f22_crdt(&input, true).expect("degraded eval should succeed");

        assert_eq!(res.merged_state_vector, base);
        assert_eq!(res.delta_ops_applied, 0);
        assert_eq!(res.execution_mode, EXECUTION_MODE_DEGRADED);
        assert_eq!(res.active_editor_count, 1);
        assert!(!res.vector_digest_sha256.is_empty());
        assert!(!res.state_checksum.is_empty());
    }
}
