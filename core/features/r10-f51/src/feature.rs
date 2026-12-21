use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const OWNER_PRECISION_SLA_PCT: f64 = 94.0;
const MODE_GRAPH: &str = "sqlite_provenance_graph_ts_linked";
const MODE_FALLBACK: &str = "ses2_flat_action_list_fallback";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionProvenanceNode {
    pub title: String,
    pub owner_speaker_id: String,
    pub audio_start_ms: u64,
    pub audio_end_ms: u64,
    pub confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F51Input {
    pub meeting_id: String,
    pub action_items: Vec<ActionProvenanceNode>,
    pub owner_precision_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F51ProvenanceState {
    pub meeting_id: String,
    pub node_count: usize,
    pub owner_precision_sla_met: bool,
    pub provenance_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f51_provenance_graph(
    input: &F51Input,
    degraded: bool,
) -> Result<F51ProvenanceState, String> {
    let meeting_id = input.meeting_id.trim();
    if meeting_id.is_empty() {
        return Err("meeting_id must not be empty".to_string());
    }
    if input.action_items.is_empty() {
        return Err("action_items must not be empty".to_string());
    }
    if !input.owner_precision_pct.is_finite() || !(0.0..=100.0).contains(&input.owner_precision_pct)
    {
        return Err("owner_precision_pct must be finite and within 0.0..=100.0".to_string());
    }

    let mut provenance_hasher = Sha256::new();
    for (idx, item) in input.action_items.iter().enumerate() {
        let title = item.title.trim();
        if title.is_empty() {
            return Err(format!("action_items[{idx}].title must not be empty"));
        }
        let owner_speaker_id = item.owner_speaker_id.trim();
        if owner_speaker_id.is_empty() {
            return Err(format!(
                "action_items[{idx}].owner_speaker_id must not be empty"
            ));
        }
        if item.audio_end_ms < item.audio_start_ms {
            return Err(format!(
                "action_items[{idx}].audio_end_ms must be >= audio_start_ms"
            ));
        }
        if !item.confidence.is_finite() || !(0.0..=1.0).contains(&item.confidence) {
            return Err(format!(
                "action_items[{idx}].confidence must be finite and within 0.0..=1.0"
            ));
        }

        let canonical = format!(
            "{idx}|{title}|{owner_speaker_id}|{}|{}|{:.6}\n",
            item.audio_start_ms, item.audio_end_ms, item.confidence
        );
        provenance_hasher.update(canonical.as_bytes());
    }

    let node_count = input.action_items.len();
    let owner_precision_sla_met = !degraded && input.owner_precision_pct >= OWNER_PRECISION_SLA_PCT;
    let provenance_digest_sha256 = hex::encode(provenance_hasher.finalize());
    let execution_mode = if degraded {
        MODE_FALLBACK.to_string()
    } else {
        MODE_GRAPH.to_string()
    };

    let mut checksum_hasher = Sha256::new();
    let state_canonical = format!(
        "{meeting_id}|{node_count}|{owner_precision_sla_met}|{provenance_digest_sha256}|{execution_mode}"
    );
    checksum_hasher.update(state_canonical.as_bytes());
    let state_checksum = hex::encode(checksum_hasher.finalize());

    Ok(F51ProvenanceState {
        meeting_id: meeting_id.to_string(),
        node_count,
        owner_precision_sla_met,
        provenance_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_node(owner: &str, start_ms: u64, end_ms: u64) -> ActionProvenanceNode {
        ActionProvenanceNode {
            title: "Finalize Q4 rollout plan".to_string(),
            owner_speaker_id: owner.to_string(),
            audio_start_ms: start_ms,
            audio_end_ms: end_ms,
            confidence: 0.96,
        }
    }

    #[test]
    fn valid_provenance_graph_meets_sla() {
        let input = F51Input {
            meeting_id: "mtg-f51-001".to_string(),
            action_items: vec![
                sample_node("spk_1", 1000, 4500),
                ActionProvenanceNode {
                    title: "Share benchmark summary".to_string(),
                    owner_speaker_id: "spk_2".to_string(),
                    audio_start_ms: 5200,
                    audio_end_ms: 9100,
                    confidence: 0.92,
                },
            ],
            owner_precision_pct: 94.5,
        };

        let state = evaluate_f51_provenance_graph(&input, false).expect("valid input");
        assert_eq!(state.meeting_id, "mtg-f51-001");
        assert_eq!(state.node_count, 2);
        assert!(state.owner_precision_sla_met);
        assert_eq!(state.execution_mode, MODE_GRAPH);
        assert_eq!(state.provenance_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);

        let repeat = evaluate_f51_provenance_graph(&input, false).expect("deterministic");
        assert_eq!(state, repeat);
    }

    #[test]
    fn rejects_empty_speaker_id_and_inverted_timestamps() {
        let empty_speaker = F51Input {
            meeting_id: "mtg-f51-002".to_string(),
            action_items: vec![sample_node("   ", 100, 500)],
            owner_precision_pct: 96.0,
        };
        assert!(evaluate_f51_provenance_graph(&empty_speaker, false).is_err());

        let inverted_ts = F51Input {
            meeting_id: "mtg-f51-003".to_string(),
            action_items: vec![sample_node("spk_1", 800, 400)],
            owner_precision_pct: 96.0,
        };
        assert!(evaluate_f51_provenance_graph(&inverted_ts, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_flat_list_fallback() {
        let input = F51Input {
            meeting_id: "mtg-f51-004".to_string(),
            action_items: vec![sample_node("spk_3", 2000, 3500)],
            owner_precision_pct: 99.0,
        };

        let state = evaluate_f51_provenance_graph(&input, true).expect("degraded input");
        assert!(!state.owner_precision_sla_met);
        assert_eq!(state.execution_mode, MODE_FALLBACK);
        assert_eq!(state.node_count, 1);
        assert_eq!(state.provenance_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
