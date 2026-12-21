use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, VecDeque};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub src: String,
    pub relation: String,
    pub dst: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F28Input {
    pub seed_entity: String,
    pub max_hops: u8,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F28GraphState {
    pub seed_entity: String,
    pub effective_hops: u8,
    pub reached_entities: Vec<String>,
    pub traversed_edge_count: usize,
    pub subgraph_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f28_lightrag(input: &F28Input, degraded: bool) -> Result<F28GraphState, String> {
    if input.seed_entity.trim().is_empty() {
        return Err("seed_entity must not be empty".to_string());
    }
    if !(1..=3).contains(&input.max_hops) {
        return Err(format!("max_hops must be in 1..=3, got {}", input.max_hops));
    }
    if input.edges.is_empty() {
        return Err("edges must not be empty".to_string());
    }

    let effective_hops = if degraded { 1 } else { input.max_hops };

    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut traversed_edges: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
    let mut queue: VecDeque<(&str, u8)> = VecDeque::new();

    reached.insert(input.seed_entity.clone());
    queue.push_back((input.seed_entity.as_str(), 0));

    while let Some((current, depth)) = queue.pop_front() {
        if depth >= effective_hops {
            continue;
        }
        for edge in &input.edges {
            if edge.src == current {
                traversed_edges.insert((
                    edge.src.as_str(),
                    edge.relation.as_str(),
                    edge.dst.as_str(),
                ));
                if reached.insert(edge.dst.clone()) {
                    queue.push_back((edge.dst.as_str(), depth + 1));
                }
            }
        }
    }

    let reached_entities: Vec<String> = reached.into_iter().collect();
    let traversed_edge_count = traversed_edges.len();

    let mut digest_hasher = Sha256::new();
    digest_hasher.update(input.seed_entity.as_bytes());
    digest_hasher.update(b"|");
    digest_hasher.update([effective_hops]);
    for entity in &reached_entities {
        digest_hasher.update(b"|");
        digest_hasher.update(entity.as_bytes());
    }
    let subgraph_digest_sha256 = hex::encode(digest_hasher.finalize());

    let execution_mode = if degraded {
        "ses2_single_hop_keyword_fallback"
    } else {
        "r42_lightrag_multihop_hybrid"
    }
    .to_string();

    let mut checksum_hasher = Sha256::new();
    checksum_hasher.update(input.seed_entity.as_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update([effective_hops]);
    checksum_hasher.update(b"|");
    checksum_hasher.update(traversed_edge_count.to_be_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update(subgraph_digest_sha256.as_bytes());
    checksum_hasher.update(b"|");
    checksum_hasher.update(execution_mode.as_bytes());
    for entity in &reached_entities {
        checksum_hasher.update(b"|");
        checksum_hasher.update(entity.as_bytes());
    }
    let state_checksum = hex::encode(checksum_hasher.finalize());

    Ok(F28GraphState {
        seed_entity: input.seed_entity.clone(),
        effective_hops,
        reached_entities,
        traversed_edge_count,
        subgraph_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_edges() -> Vec<GraphEdge> {
        vec![
            GraphEdge {
                src: "alice".to_string(),
                relation: "works_with".to_string(),
                dst: "bob".to_string(),
            },
            GraphEdge {
                src: "bob".to_string(),
                relation: "owns".to_string(),
                dst: "project_alpha".to_string(),
            },
            GraphEdge {
                src: "project_alpha".to_string(),
                relation: "depends_on".to_string(),
                dst: "service_x".to_string(),
            },
        ]
    }

    #[test]
    fn two_hop_bfs_reaches_transitive_nodes() {
        let input = F28Input {
            seed_entity: "alice".to_string(),
            max_hops: 2,
            edges: sample_edges(),
        };
        let state = evaluate_f28_lightrag(&input, false).expect("valid 2-hop input");
        assert_eq!(state.effective_hops, 2);
        assert_eq!(
            state.reached_entities,
            vec![
                "alice".to_string(),
                "bob".to_string(),
                "project_alpha".to_string(),
            ]
        );
        assert_eq!(state.traversed_edge_count, 2);
        assert_eq!(state.execution_mode, "r42_lightrag_multihop_hybrid");
        assert_eq!(state.subgraph_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn invalid_max_hops_rejected() {
        let input_zero = F28Input {
            seed_entity: "alice".to_string(),
            max_hops: 0,
            edges: sample_edges(),
        };
        assert!(evaluate_f28_lightrag(&input_zero, false).is_err());

        let input_four = F28Input {
            seed_entity: "alice".to_string(),
            max_hops: 4,
            edges: sample_edges(),
        };
        assert!(evaluate_f28_lightrag(&input_four, false).is_err());
    }

    #[test]
    fn degraded_mode_caps_traversal_at_one_hop() {
        let input = F28Input {
            seed_entity: "alice".to_string(),
            max_hops: 3,
            edges: sample_edges(),
        };
        let state = evaluate_f28_lightrag(&input, true).expect("valid degraded input");
        assert_eq!(state.effective_hops, 1);
        assert_eq!(
            state.reached_entities,
            vec!["alice".to_string(), "bob".to_string()]
        );
        assert_eq!(state.traversed_edge_count, 1);
        assert_eq!(state.execution_mode, "ses2_single_hop_keyword_fallback");
    }
}
