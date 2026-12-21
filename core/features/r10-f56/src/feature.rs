use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F56Input {
    pub rep_talk_ratio_pct: f64,
    pub cue_latency_ms: u32,
    pub cards_emitted_last_min: u8,
    pub private_local_hud: bool,
    pub detected_objection: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F56CoachingState {
    pub emit_battlecard: bool,
    pub suppression_reason: Option<String>,
    pub cue_sla_met: bool,
    pub talk_ratio_balanced: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f56_coaching_hud(
    input: &F56Input,
    degraded: bool,
) -> Result<F56CoachingState, String> {
    if !input.private_local_hud {
        return Err("private_local_hud must be true; refusing to emit coaching cues".to_string());
    }

    if !input.rep_talk_ratio_pct.is_finite() || !(0.0..=100.0).contains(&input.rep_talk_ratio_pct) {
        return Err("rep_talk_ratio_pct must be a finite value between 0.0 and 100.0".to_string());
    }

    let objection = input.detected_objection.trim().to_ascii_lowercase();
    if !matches!(
        objection.as_str(),
        "pricing" | "security" | "competitor" | "timeline" | "none"
    ) {
        return Err(format!(
            "unsupported detected_objection '{}'; expected pricing, security, competitor, timeline, or none",
            input.detected_objection
        ));
    }

    if input.cue_latency_ms == 0 || input.cue_latency_ms > 30_000 {
        return Err("cue_latency_ms must be between 1 and 30000".to_string());
    }

    let (emit_battlecard, suppression_reason) = if degraded {
        (false, Some("degraded_post_call_only".to_string()))
    } else if objection == "none" {
        (false, Some("no_objection".to_string()))
    } else if input.cards_emitted_last_min >= 1 {
        (false, Some("rate_capped_max_1_per_min".to_string()))
    } else {
        (true, None)
    };

    let cue_sla_met = !degraded && input.cue_latency_ms < 1200;
    let talk_ratio_balanced = (30.0..=55.0).contains(&input.rep_talk_ratio_pct);
    let execution_mode = if degraded {
        "ses2_post_call_summary_cues".to_string()
    } else {
        "private_local_streaming_hud".to_string()
    };

    let mut hasher = Sha256::new();
    hasher.update(
        format!(
            "{emit_battlecard}|{}|{cue_sla_met}|{talk_ratio_balanced}|{execution_mode}|{objection}|{:.4}|{}|{}",
            suppression_reason.as_deref().unwrap_or(""),
            input.rep_talk_ratio_pct,
            input.cue_latency_ms,
            input.cards_emitted_last_min
        )
        .as_bytes(),
    );
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F56CoachingState {
        emit_battlecard,
        suppression_reason,
        cue_sla_met,
        talk_ratio_balanced,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pricing_objection_under_sla_emits_battlecard() {
        let input = F56Input {
            rep_talk_ratio_pct: 42.5,
            cue_latency_ms: 850,
            cards_emitted_last_min: 0,
            private_local_hud: true,
            detected_objection: "pricing".to_string(),
        };

        let state = evaluate_f56_coaching_hud(&input, false).expect("valid coaching hud input");
        assert!(state.emit_battlecard);
        assert_eq!(state.suppression_reason, None);
        assert!(state.cue_sla_met);
        assert!(state.talk_ratio_balanced);
        assert_eq!(state.execution_mode, "private_local_streaming_hud");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rate_cap_suppresses_battlecard_when_card_already_emitted() {
        let input = F56Input {
            rep_talk_ratio_pct: 60.0,
            cue_latency_ms: 900,
            cards_emitted_last_min: 1,
            private_local_hud: true,
            detected_objection: "competitor".to_string(),
        };

        let state = evaluate_f56_coaching_hud(&input, false).expect("valid coaching hud input");
        assert!(!state.emit_battlecard);
        assert_eq!(
            state.suppression_reason.as_deref(),
            Some("rate_capped_max_1_per_min")
        );
        assert!(state.cue_sla_met);
        assert!(!state.talk_ratio_balanced);
    }

    #[test]
    fn private_local_hud_false_is_rejected() {
        let input = F56Input {
            rep_talk_ratio_pct: 40.0,
            cue_latency_ms: 500,
            cards_emitted_last_min: 0,
            private_local_hud: false,
            detected_objection: "security".to_string(),
        };

        let err = evaluate_f56_coaching_hud(&input, false).expect_err("must fail closed");
        assert!(err.contains("private_local_hud"));
    }
}
