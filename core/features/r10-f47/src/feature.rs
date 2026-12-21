use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const REDACTED_MARKER: &str = "[REDACTED_PII]";
const MODE_FULL: &str = "onnx_local_ner_plus_pcm_bleep";
const MODE_DEGRADED: &str = "ses2_text_only_pattern_scrub";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F47Input {
    pub transcript_text: String,
    pub sliding_window_secs: u32,
    pub on_device_only: bool,
    pub recall_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F47RedactorState {
    pub redacted_text: String,
    pub redaction_count: usize,
    pub pcm_bleep_masks: usize,
    pub recall_sla_met: bool,
    pub redacted_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn is_pii_token(token: &str) -> bool {
    if token.contains('@') {
        return true;
    }
    let digit_count = token.bytes().filter(u8::is_ascii_digit).count();
    digit_count == 9 || (13..=19).contains(&digit_count)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn evaluate_f47_pii_redactor(
    input: &F47Input,
    degraded: bool,
) -> Result<F47RedactorState, String> {
    if !input.on_device_only {
        return Err("on_device_only must be true; PII redaction fails closed".to_string());
    }
    if input.transcript_text.trim().is_empty() {
        return Err("transcript_text must not be empty".to_string());
    }
    if !(1..=10).contains(&input.sliding_window_secs) {
        return Err("sliding_window_secs must be within 1..=10".to_string());
    }
    if !input.recall_pct.is_finite() || !(0.0..=100.0).contains(&input.recall_pct) {
        return Err("recall_pct must be finite and within 0.0..=100.0".to_string());
    }

    let mut redaction_count = 0usize;
    let redacted_tokens: Vec<&str> = input
        .transcript_text
        .split_whitespace()
        .map(|token| {
            if is_pii_token(token) {
                redaction_count += 1;
                REDACTED_MARKER
            } else {
                token
            }
        })
        .collect();
    let redacted_text = redacted_tokens.join(" ");

    let pcm_bleep_masks = if degraded { 0 } else { redaction_count };
    let recall_sla_met = !degraded && input.recall_pct >= 99.0;
    let execution_mode = if degraded { MODE_DEGRADED } else { MODE_FULL }.to_string();

    let redacted_digest_sha256 = sha256_hex(redacted_text.as_bytes());
    let checksum_payload = format!(
        "{redacted_digest_sha256}|{redaction_count}|{pcm_bleep_masks}|{recall_sla_met}|{execution_mode}"
    );
    let state_checksum = sha256_hex(checksum_payload.as_bytes());

    Ok(F47RedactorState {
        redacted_text,
        redaction_count,
        pcm_bleep_masks,
        recall_sla_met,
        redacted_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_ssn_pan_email_and_meets_recall_sla() {
        let input = F47Input {
            transcript_text: "SSN 123-45-6789 card 4111-1111-1111-1111 email user@example.com ok"
                .to_string(),
            sliding_window_secs: 5,
            on_device_only: true,
            recall_pct: 99.4,
        };

        let state = evaluate_f47_pii_redactor(&input, false).expect("valid on-device input");
        assert_eq!(
            state.redacted_text,
            "SSN [REDACTED_PII] card [REDACTED_PII] email [REDACTED_PII] ok"
        );
        assert_eq!(state.redaction_count, 3);
        assert_eq!(state.pcm_bleep_masks, 3);
        assert!(state.recall_sla_met);
        assert_eq!(state.execution_mode, "onnx_local_ner_plus_pcm_bleep");
        assert_eq!(state.redacted_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_when_not_on_device_only() {
        let input = F47Input {
            transcript_text: "email alice@example.com".to_string(),
            sliding_window_secs: 3,
            on_device_only: false,
            recall_pct: 99.5,
        };

        let err = evaluate_f47_pii_redactor(&input, false).expect_err("must fail closed");
        assert!(err.contains("on_device_only"));
    }

    #[test]
    fn degraded_mode_uses_text_only_pattern_scrub() {
        let input = F47Input {
            transcript_text: "contact bob@example.com SSN 987654321".to_string(),
            sliding_window_secs: 10,
            on_device_only: true,
            recall_pct: 99.9,
        };

        let state = evaluate_f47_pii_redactor(&input, true).expect("valid degraded input");
        assert_eq!(
            state.redacted_text,
            "contact [REDACTED_PII] SSN [REDACTED_PII]"
        );
        assert_eq!(state.redaction_count, 2);
        assert_eq!(state.pcm_bleep_masks, 0);
        assert!(!state.recall_sla_met);
        assert_eq!(state.execution_mode, "ses2_text_only_pattern_scrub");
        assert_eq!(state.redacted_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
