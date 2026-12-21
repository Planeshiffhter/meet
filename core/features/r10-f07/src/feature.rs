use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F07MeetingDoc {
    pub meeting_id: String,
    pub text: String,
    pub embedding: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F07Input {
    pub query_text: String,
    pub query_embedding: Vec<f32>,
    pub documents: Vec<F07MeetingDoc>,
    #[serde(default = "default_top_k")]
    pub top_k: usize,
    #[serde(default)]
    pub retry_attempt: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F07SearchHit {
    pub meeting_id: String,
    pub hybrid_score: f64,
    pub cosine_similarity: f64,
    pub lexical_overlap: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F07SearchState {
    pub hits: Vec<F07SearchHit>,
    pub recommended_backoff_ms: u64,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn default_top_k() -> usize {
    10
}

fn tokenize_lower(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn compute_lexical_overlap(query_tokens: &HashSet<String>, doc_text: &str) -> f64 {
    if query_tokens.is_empty() {
        return 0.0;
    }
    let doc_tokens = tokenize_lower(doc_text);
    let matches = query_tokens.intersection(&doc_tokens).count();
    (matches as f64 / query_tokens.len() as f64).clamp(0.0, 1.0)
}

fn compute_cosine_similarity(query: &[f32], doc: &[f32]) -> f64 {
    let mut dot = 0.0_f64;
    let mut q_norm_sq = 0.0_f64;
    let mut d_norm_sq = 0.0_f64;
    for (&q, &d) in query.iter().zip(doc.iter()) {
        let qf = f64::from(q);
        let df = f64::from(d);
        dot += qf * df;
        q_norm_sq += qf * qf;
        d_norm_sq += df * df;
    }
    let denom = q_norm_sq.sqrt() * d_norm_sq.sqrt();
    if denom == 0.0 || !denom.is_finite() {
        return 0.0;
    }
    (dot / denom).clamp(-1.0, 1.0)
}

fn compute_state_checksum(
    execution_mode: &str,
    recommended_backoff_ms: u64,
    hits: &[F07SearchHit],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(execution_mode.as_bytes());
    hasher.update(b"|");
    hasher.update(recommended_backoff_ms.to_be_bytes());
    for hit in hits {
        hasher.update(b"|");
        hasher.update(hit.meeting_id.as_bytes());
        hasher.update(b":");
        hasher.update(format!("{:.8}", hit.hybrid_score).as_bytes());
        hasher.update(b":");
        hasher.update(format!("{:.8}", hit.cosine_similarity).as_bytes());
        hasher.update(b":");
        hasher.update(format!("{:.8}", hit.lexical_overlap).as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub fn evaluate_f07_search(input: &F07Input, degraded: bool) -> Result<F07SearchState, String> {
    if input.query_text.trim().is_empty() {
        return Err("query_text must not be empty".to_string());
    }
    if input.documents.is_empty() {
        return Err("documents must not be empty".to_string());
    }
    if !(1..=100).contains(&input.top_k) {
        return Err("top_k must be in 1..=100".to_string());
    }

    if !degraded {
        if input.query_embedding.is_empty() {
            return Err("query_embedding must not be empty in non-degraded mode".to_string());
        }
        if input.query_embedding.iter().any(|v| !v.is_finite()) {
            return Err("query_embedding must contain only finite floats".to_string());
        }
        let expected_dim = input.query_embedding.len();
        for doc in &input.documents {
            if doc.embedding.len() != expected_dim {
                return Err(format!(
                    "embedding dimension mismatch for meeting {}: expected {}, got {}",
                    doc.meeting_id,
                    expected_dim,
                    doc.embedding.len()
                ));
            }
            if doc.embedding.iter().any(|v| !v.is_finite()) {
                return Err(format!(
                    "document embedding for meeting {} must contain only finite floats",
                    doc.meeting_id
                ));
            }
        }
    }

    let query_tokens = tokenize_lower(&input.query_text);
    let mut hits: Vec<F07SearchHit> = input
        .documents
        .iter()
        .map(|doc| {
            let cosine_similarity = if degraded {
                0.0
            } else {
                compute_cosine_similarity(&input.query_embedding, &doc.embedding)
            };
            let lexical_overlap = compute_lexical_overlap(&query_tokens, &doc.text);
            let hybrid_score = if degraded {
                lexical_overlap
            } else {
                0.7 * ((cosine_similarity + 1.0) / 2.0) + 0.3 * lexical_overlap
            };
            F07SearchHit {
                meeting_id: doc.meeting_id.clone(),
                hybrid_score,
                cosine_similarity,
                lexical_overlap,
            }
        })
        .collect();

    hits.sort_by(|a, b| {
        b.hybrid_score
            .total_cmp(&a.hybrid_score)
            .then_with(|| a.meeting_id.cmp(&b.meeting_id))
    });
    hits.truncate(input.top_k);

    let recommended_backoff_ms =
        (250u64.saturating_mul(1u64 << input.retry_attempt.min(6))).min(30_000);
    let execution_mode = if degraded {
        "ses2_lexical_search_fallback"
    } else {
        "cross_meeting_hybrid_semantic_search"
    }
    .to_string();
    let state_checksum = compute_state_checksum(&execution_mode, recommended_backoff_ms, &hits);

    Ok(F07SearchState {
        hits,
        recommended_backoff_ms,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_cosine_and_lexical_ranking() {
        let input = F07Input {
            query_text: "quarterly budget review".to_string(),
            query_embedding: vec![1.0, 0.0],
            documents: vec![
                F07MeetingDoc {
                    meeting_id: "m-2".to_string(),
                    text: "quarterly planning sync".to_string(),
                    embedding: vec![0.0, 1.0],
                },
                F07MeetingDoc {
                    meeting_id: "m-1".to_string(),
                    text: "quarterly budget review notes".to_string(),
                    embedding: vec![1.0, 0.0],
                },
                F07MeetingDoc {
                    meeting_id: "m-3".to_string(),
                    text: "budget forecast".to_string(),
                    embedding: vec![0.8, 0.6],
                },
            ],
            top_k: 2,
            retry_attempt: 1,
        };

        let state = evaluate_f07_search(&input, false).expect("search should succeed");
        assert_eq!(state.execution_mode, "cross_meeting_hybrid_semantic_search");
        assert_eq!(state.recommended_backoff_ms, 500);
        assert_eq!(state.hits.len(), 2);
        assert_eq!(state.hits[0].meeting_id, "m-1");
        assert_eq!(state.hits[1].meeting_id, "m-3");
        assert!((state.hits[0].hybrid_score - 1.0).abs() < 1e-9);
        assert!((state.hits[0].cosine_similarity - 1.0).abs() < 1e-9);
        assert!((state.hits[0].lexical_overlap - 1.0).abs() < 1e-9);
        assert_eq!(state.state_checksum.len(), 64);

        let repeat = evaluate_f07_search(&input, false).expect("repeat search should succeed");
        assert_eq!(state.state_checksum, repeat.state_checksum);
    }

    #[test]
    fn rejects_embedding_dimension_mismatch() {
        let input = F07Input {
            query_text: "roadmap".to_string(),
            query_embedding: vec![1.0, 0.0, 0.0],
            documents: vec![F07MeetingDoc {
                meeting_id: "m-bad".to_string(),
                text: "roadmap discussion".to_string(),
                embedding: vec![1.0, 0.0],
            }],
            top_k: 5,
            retry_attempt: 0,
        };

        let err = evaluate_f07_search(&input, false).expect_err("should fail on dim mismatch");
        assert!(err.contains("dimension mismatch"));
    }

    #[test]
    fn degraded_lexical_fallback_and_backoff_cap() {
        let input = F07Input {
            query_text: "launch checklist alpha".to_string(),
            query_embedding: vec![],
            documents: vec![
                F07MeetingDoc {
                    meeting_id: "m-b".to_string(),
                    text: "launch checklist".to_string(),
                    embedding: vec![],
                },
                F07MeetingDoc {
                    meeting_id: "m-a".to_string(),
                    text: "launch checklist".to_string(),
                    embedding: vec![],
                },
                F07MeetingDoc {
                    meeting_id: "m-c".to_string(),
                    text: "alpha launch checklist".to_string(),
                    embedding: vec![],
                },
            ],
            top_k: 10,
            retry_attempt: 20,
        };

        let state = evaluate_f07_search(&input, true).expect("degraded search should succeed");
        assert_eq!(state.execution_mode, "ses2_lexical_search_fallback");
        assert_eq!(state.recommended_backoff_ms, 16_000);
        assert_eq!(state.hits.len(), 3);
        assert_eq!(state.hits[0].meeting_id, "m-c");
        assert_eq!(state.hits[1].meeting_id, "m-a");
        assert_eq!(state.hits[2].meeting_id, "m-b");
        assert!((state.hits[0].cosine_similarity - 0.0).abs() < 1e-9);
        assert!((state.hits[0].hybrid_score - 1.0).abs() < 1e-9);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
