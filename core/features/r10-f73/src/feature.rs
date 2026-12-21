use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F73Input {
    pub ephemeral_session_bias: bool,
    pub local_ner_only: bool,
    pub candidate_terms: Vec<String>,
    pub attendee_name_acc_gain_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F73HotwordState {
    pub harvested_proper_nouns: Vec<String>,
    pub filtered_noise_count: usize,
    pub accuracy_gain_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

const NOISE_WORDS: [&str; 5] = ["meeting", "invite", "zoom", "sync", "call"];

pub fn evaluate_f73_hotword_harvester(
    input: &F73Input,
    degraded: bool,
) -> Result<F73HotwordState, String> {
    if !input.ephemeral_session_bias {
        return Err("ephemeral_session_bias must be true".to_string());
    }
    if !input.local_ner_only {
        return Err("local_ner_only invariant must be true".to_string());
    }
    if input.candidate_terms.is_empty() {
        return Err("candidate_terms must be non-empty".to_string());
    }
    if !input.attendee_name_acc_gain_pct.is_finite()
        || !(0.0..=100.0).contains(&input.attendee_name_acc_gain_pct)
    {
        return Err("attendee_name_acc_gain_pct must be finite and within 0.0..=100.0".to_string());
    }

    let mut harvested_proper_nouns = Vec::new();
    let mut filtered_noise_count = 0usize;

    for term in &input.candidate_terms {
        let trimmed = term.trim();
        let starts_with_upper_ascii =
            matches!(trimmed.as_bytes().first(), Some(b) if b.is_ascii_uppercase());
        let is_noise = NOISE_WORDS.contains(&trimmed.to_ascii_lowercase().as_str());

        if !trimmed.is_empty() && starts_with_upper_ascii && !is_noise {
            harvested_proper_nouns.push(trimmed.to_string());
        } else {
            filtered_noise_count += 1;
        }
    }

    let accuracy_gain_sla_met =
        !degraded && !harvested_proper_nouns.is_empty() && input.attendee_name_acc_gain_pct >= 40.0;

    let execution_mode = if degraded {
        "ses2_static_vocab_list_only"
    } else {
        "local_ner_ephemeral_session_hotwords"
    }
    .to_string();

    let mut hasher = Sha256::new();
    hasher.update(execution_mode.as_bytes());
    hasher.update(b"|");
    hasher.update(filtered_noise_count.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(if accuracy_gain_sla_met { b"1" } else { b"0" });
    hasher.update(b"|");
    for term in &harvested_proper_nouns {
        hasher.update(term.as_bytes());
        hasher.update(b",");
    }
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F73HotwordState {
        harvested_proper_nouns,
        filtered_noise_count,
        accuracy_gain_sla_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_noise_words_keeps_proper_nouns_and_meets_sla() {
        let input = F73Input {
            ephemeral_session_bias: true,
            local_ner_only: true,
            candidate_terms: vec![
                "  Priya  ".to_string(),
                "Meeting".to_string(),
                "zoom".to_string(),
                "Kubernetes".to_string(),
                "Sync".to_string(),
                "call".to_string(),
                "Invite".to_string(),
                "roadmap".to_string(),
                "   ".to_string(),
                "Apollo".to_string(),
            ],
            attendee_name_acc_gain_pct: 42.5,
        };

        let state = evaluate_f73_hotword_harvester(&input, false).expect("should succeed");
        assert_eq!(
            state.harvested_proper_nouns,
            vec!["Priya", "Kubernetes", "Apollo"]
        );
        assert_eq!(state.filtered_noise_count, 7);
        assert!(state.accuracy_gain_sla_met);
        assert_eq!(state.execution_mode, "local_ner_ephemeral_session_hotwords");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_ephemeral_session_bias_false() {
        let input = F73Input {
            ephemeral_session_bias: false,
            local_ner_only: true,
            candidate_terms: vec!["Priya".to_string()],
            attendee_name_acc_gain_pct: 45.0,
        };

        assert!(evaluate_f73_hotword_harvester(&input, false).is_err());
    }

    #[test]
    fn rejects_local_ner_only_false() {
        let input = F73Input {
            ephemeral_session_bias: true,
            local_ner_only: false,
            candidate_terms: vec!["Priya".to_string()],
            attendee_name_acc_gain_pct: 45.0,
        };

        assert!(evaluate_f73_hotword_harvester(&input, false).is_err());
    }
}
