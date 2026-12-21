use meet_auth_guard::{encrypt_aes256_gcm, SigningSecret};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const VAULT_DOMAIN: &str = "meet.f06.transcript_vault.v1";

fn default_rrf_k() -> u32 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F06CandidateDoc {
    pub doc_id: String,
    pub lexical_rank: u32,
    pub semantic_rank: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F06Input {
    pub meeting_id: String,
    pub transcript_plaintext: String,
    pub query_terms: Vec<String>,
    pub candidates: Vec<F06CandidateDoc>,
    #[serde(default = "default_rrf_k")]
    pub rrf_k: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F06RankedHit {
    pub doc_id: String,
    pub rrf_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F06VaultState {
    pub meeting_id: String,
    pub ciphertext_aes256_gcm: String,
    pub plaintext_sha256: String,
    pub ranked_hits: Vec<F06RankedHit>,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn process_f06_vault(
    input: &F06Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F06VaultState, String> {
    if input.meeting_id.trim().is_empty() {
        return Err("meeting_id must not be empty".to_string());
    }
    if input.transcript_plaintext.trim().is_empty() {
        return Err("transcript_plaintext must not be empty".to_string());
    }
    if !(1..=1000).contains(&input.rrf_k) {
        return Err("rrf_k must be in range 1..=1000".to_string());
    }

    let ciphertext_aes256_gcm = encrypt_aes256_gcm(
        signing_secret,
        VAULT_DOMAIN,
        tenant_id.as_bytes(),
        input.transcript_plaintext.as_bytes(),
    )
    .map_err(|err| format!("failed to encrypt transcript vault payload: {err}"))?;

    let mut plaintext_hasher = Sha256::new();
    plaintext_hasher.update(input.transcript_plaintext.as_bytes());
    let plaintext_sha256 = hex::encode(plaintext_hasher.finalize());

    let k = f64::from(input.rrf_k);
    let mut ranked_hits = Vec::with_capacity(input.candidates.len());

    for candidate in &input.candidates {
        if candidate.lexical_rank == 0 {
            return Err(format!(
                "invalid lexical_rank 0 for candidate '{}': must be >= 1",
                candidate.doc_id
            ));
        }
        if !degraded && candidate.semantic_rank == 0 {
            return Err(format!(
                "invalid semantic_rank 0 for candidate '{}': must be >= 1",
                candidate.doc_id
            ));
        }

        let lexical_score = 1.0 / (k + f64::from(candidate.lexical_rank));
        let rrf_score = if degraded {
            lexical_score
        } else {
            lexical_score + (1.0 / (k + f64::from(candidate.semantic_rank)))
        };

        ranked_hits.push(F06RankedHit {
            doc_id: candidate.doc_id.clone(),
            rrf_score,
        });
    }

    ranked_hits.sort_by(|a, b| {
        b.rrf_score
            .total_cmp(&a.rrf_score)
            .then_with(|| a.doc_id.cmp(&b.doc_id))
    });

    let execution_mode = if degraded {
        "ses2_lexical_vault_fallback"
    } else {
        "encrypted_sqlite_rrf_vault"
    }
    .to_string();

    let mut state_hasher = Sha256::new();
    state_hasher.update(input.meeting_id.as_bytes());
    state_hasher.update(b":");
    state_hasher.update(plaintext_sha256.as_bytes());
    state_hasher.update(b":");
    state_hasher.update(ranked_hits.len().to_string().as_bytes());
    state_hasher.update(b":");
    state_hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(state_hasher.finalize());

    Ok(F06VaultState {
        meeting_id: input.meeting_id.clone(),
        ciphertext_aes256_gcm,
        plaintext_sha256,
        ranked_hits,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use meet_auth_guard::decrypt_aes256_gcm;

    fn test_secret() -> SigningSecret {
        SigningSecret::new("f06-vault-unit-key-material-9f8e7d6c5b4a").expect("valid signing key")
    }

    #[test]
    fn aes256_gcm_roundtrip_and_rrf_ranking() {
        let secret = test_secret();
        let tenant_id = "tenant-alpha";
        let input = F06Input {
            meeting_id: "mtg-2026-01".to_string(),
            transcript_plaintext: "Q4 roadmap budget approved with hardware security module."
                .to_string(),
            query_terms: vec!["roadmap".to_string(), "budget".to_string()],
            candidates: vec![
                F06CandidateDoc {
                    doc_id: "doc-b".to_string(),
                    lexical_rank: 3,
                    semantic_rank: 2,
                },
                F06CandidateDoc {
                    doc_id: "doc-a".to_string(),
                    lexical_rank: 1,
                    semantic_rank: 2,
                },
                F06CandidateDoc {
                    doc_id: "doc-c".to_string(),
                    lexical_rank: 2,
                    semantic_rank: 1,
                },
            ],
            rrf_k: 60,
        };

        let state = process_f06_vault(&input, tenant_id, &secret, false).expect("vault succeeds");

        let decrypted = decrypt_aes256_gcm(
            &secret,
            VAULT_DOMAIN,
            tenant_id.as_bytes(),
            &state.ciphertext_aes256_gcm,
        )
        .expect("decrypt succeeds");
        assert_eq!(
            String::from_utf8(decrypted).expect("valid utf8"),
            input.transcript_plaintext
        );
        assert_eq!(state.execution_mode, "encrypted_sqlite_rrf_vault");
        assert_eq!(state.plaintext_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);

        // doc-a and doc-c tie at 1/61 + 1/62; ascending doc_id breaks the tie.
        assert_eq!(state.ranked_hits.len(), 3);
        assert_eq!(state.ranked_hits[0].doc_id, "doc-a");
        assert_eq!(state.ranked_hits[1].doc_id, "doc-c");
        assert_eq!(state.ranked_hits[2].doc_id, "doc-b");
        let expected_top = (1.0 / 61.0) + (1.0 / 62.0);
        assert!((state.ranked_hits[0].rrf_score - expected_top).abs() < 1e-12);
    }

    #[test]
    fn rejects_empty_plaintext_and_invalid_ranks() {
        let secret = test_secret();

        let empty_plaintext = F06Input {
            meeting_id: "mtg-2026-02".to_string(),
            transcript_plaintext: "   ".to_string(),
            query_terms: vec!["sync".to_string()],
            candidates: vec![],
            rrf_k: 60,
        };
        assert!(process_f06_vault(&empty_plaintext, "tenant-a", &secret, false).is_err());

        let zero_lexical_rank = F06Input {
            meeting_id: "mtg-2026-02".to_string(),
            transcript_plaintext: "Valid transcript body.".to_string(),
            query_terms: vec!["sync".to_string()],
            candidates: vec![F06CandidateDoc {
                doc_id: "doc-1".to_string(),
                lexical_rank: 0,
                semantic_rank: 1,
            }],
            rrf_k: 60,
        };
        assert!(process_f06_vault(&zero_lexical_rank, "tenant-a", &secret, false).is_err());

        let zero_semantic_rank = F06Input {
            meeting_id: "mtg-2026-02".to_string(),
            transcript_plaintext: "Valid transcript body.".to_string(),
            query_terms: vec!["sync".to_string()],
            candidates: vec![F06CandidateDoc {
                doc_id: "doc-1".to_string(),
                lexical_rank: 1,
                semantic_rank: 0,
            }],
            rrf_k: 60,
        };
        assert!(process_f06_vault(&zero_semantic_rank, "tenant-a", &secret, false).is_err());

        let invalid_k = F06Input {
            meeting_id: "mtg-2026-02".to_string(),
            transcript_plaintext: "Valid transcript body.".to_string(),
            query_terms: vec!["sync".to_string()],
            candidates: vec![],
            rrf_k: 1001,
        };
        assert!(process_f06_vault(&invalid_k, "tenant-a", &secret, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_lexical_fallback() {
        let secret = test_secret();
        let input = F06Input {
            meeting_id: "mtg-2026-03".to_string(),
            transcript_plaintext: "Fallback search transcript.".to_string(),
            query_terms: vec!["fallback".to_string()],
            candidates: vec![
                F06CandidateDoc {
                    doc_id: "doc-sem-first".to_string(),
                    lexical_rank: 4,
                    semantic_rank: 1,
                },
                F06CandidateDoc {
                    doc_id: "doc-lex-first".to_string(),
                    lexical_rank: 1,
                    semantic_rank: 0,
                },
            ],
            rrf_k: 60,
        };

        let state = process_f06_vault(&input, "tenant-b", &secret, true).expect("fallback works");
        assert_eq!(state.execution_mode, "ses2_lexical_vault_fallback");
        assert_eq!(state.ranked_hits[0].doc_id, "doc-lex-first");
        assert_eq!(state.ranked_hits[1].doc_id, "doc-sem-first");
        assert!((state.ranked_hits[0].rrf_score - (1.0 / 61.0)).abs() < 1e-12);
        assert!((state.ranked_hits[1].rrf_score - (1.0 / 64.0)).abs() < 1e-12);
    }
}
