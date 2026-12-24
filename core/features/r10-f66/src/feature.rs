use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordToken {
    pub word_id: u64,
    pub text: String,
    pub is_filler: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F66Input {
    pub immutable_raw_track: bool,
    pub word_id_anchor_enabled: bool,
    pub tokens: Vec<WordToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F66DualFormatState {
    pub verbatim_text: String,
    pub clean_read_text: String,
    pub raw_track_sha256: String,
    pub verbatim_fidelity_pct: f64,
    pub anchored_word_count: usize,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn evaluate_f66_dual_formatter(
    input: &F66Input,
    degraded: bool,
) -> Result<F66DualFormatState, String> {
    if !input.immutable_raw_track {
        return Err("immutable_raw_track must be enabled".to_string());
    }
    if !input.word_id_anchor_enabled {
        return Err(
            "word_id_anchor_enabled must be enabled to prevent timestamp drift".to_string(),
        );
    }
    if input.tokens.is_empty() {
        return Err("tokens must not be empty".to_string());
    }
    for token in &input.tokens {
        if token.text.trim().is_empty() {
            return Err(format!("token {} has empty trimmed text", token.word_id));
        }
    }

    let verbatim_text = input
        .tokens
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<&str>>()
        .join(" ");

    let clean_read_text = if degraded {
        verbatim_text.clone()
    } else {
        input
            .tokens
            .iter()
            .filter(|t| {
                if t.is_filler {
                    return false;
                }
                let lower = t.text.trim().to_ascii_lowercase();
                lower != "um" && lower != "uh"
            })
            .map(|t| t.text.as_str())
            .collect::<Vec<&str>>()
            .join(" ")
    };

    let raw_track_sha256 = sha256_hex(verbatim_text.as_bytes());
    let verbatim_fidelity_pct = 100.0_f64;
    let anchored_word_count = input.tokens.len();
    let execution_mode = if degraded {
        "ses2_verbatim_only_raw_track".to_string()
    } else {
        "dual_track_verbatim_and_clean_read".to_string()
    };

    let checksum_payload = format!(
        "{}|{}|{}|{:.2}|{}|{}",
        verbatim_text,
        clean_read_text,
        raw_track_sha256,
        verbatim_fidelity_pct,
        anchored_word_count,
        execution_mode
    );
    let state_checksum = sha256_hex(checksum_payload.as_bytes());

    Ok(F66DualFormatState {
        verbatim_text,
        clean_read_text,
        raw_track_sha256,
        verbatim_fidelity_pct,
        anchored_word_count,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tokens() -> Vec<WordToken> {
        vec![
            WordToken {
                word_id: 1,
                text: "We".to_string(),
                is_filler: false,
            },
            WordToken {
                word_id: 2,
                text: "um".to_string(),
                is_filler: false,
            },
            WordToken {
                word_id: 3,
                text: "object".to_string(),
                is_filler: false,
            },
            WordToken {
                word_id: 4,
                text: "like".to_string(),
                is_filler: true,
            },
            WordToken {
                word_id: 5,
                text: "uh".to_string(),
                is_filler: false,
            },
            WordToken {
                word_id: 6,
                text: "now.".to_string(),
                is_filler: false,
            },
        ]
    }

    #[test]
    fn preserves_verbatim_and_strips_fillers_in_clean_read() {
        let input = F66Input {
            immutable_raw_track: true,
            word_id_anchor_enabled: true,
            tokens: sample_tokens(),
        };

        let state = evaluate_f66_dual_formatter(&input, false).expect("valid dual format");
        assert_eq!(state.verbatim_text, "We um object like uh now.");
        assert_eq!(state.clean_read_text, "We object now.");
        assert_eq!(state.verbatim_fidelity_pct, 100.0);
        assert_eq!(state.anchored_word_count, 6);
        assert_eq!(state.execution_mode, "dual_track_verbatim_and_clean_read");
        assert_eq!(state.raw_track_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_mutable_raw_track() {
        let input = F66Input {
            immutable_raw_track: false,
            word_id_anchor_enabled: true,
            tokens: sample_tokens(),
        };

        let err = evaluate_f66_dual_formatter(&input, false).expect_err("should fail closed");
        assert!(err.contains("immutable_raw_track"));
    }

    #[test]
    fn degraded_mode_returns_raw_verbatim_track() {
        let input = F66Input {
            immutable_raw_track: true,
            word_id_anchor_enabled: true,
            tokens: sample_tokens(),
        };

        let state = evaluate_f66_dual_formatter(&input, true).expect("valid degraded state");
        assert_eq!(state.verbatim_text, "We um object like uh now.");
        assert_eq!(state.clean_read_text, state.verbatim_text);
        assert_eq!(state.execution_mode, "ses2_verbatim_only_raw_track");
        assert_eq!(state.anchored_word_count, 6);
    }
}
