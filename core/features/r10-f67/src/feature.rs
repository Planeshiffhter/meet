use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F67Input {
    pub ephemeral_overlay: bool,
    pub source_lang: String,
    pub target_lang: String,
    pub speech_to_caption_ms: u32,
    pub stable_prefix_text: String,
    pub unstable_suffix_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F67CaptionState {
    pub source_lang: String,
    pub target_lang: String,
    pub prefix_locked: bool,
    pub latency_sla_met: bool,
    pub rendered_caption: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f67_translated_captions(
    input: &F67Input,
    degraded: bool,
) -> Result<F67CaptionState, String> {
    if !input.ephemeral_overlay {
        return Err("ephemeral_overlay must be true (fail-closed)".to_string());
    }

    let source_lang = input.source_lang.trim();
    if source_lang.is_empty() || source_lang.chars().count() > 16 {
        return Err("source_lang must be non-empty and at most 16 characters".to_string());
    }

    let target_lang = input.target_lang.trim();
    if target_lang.is_empty() || target_lang.chars().count() > 16 {
        return Err("target_lang must be non-empty and at most 16 characters".to_string());
    }

    let stable_prefix = input.stable_prefix_text.trim();
    if stable_prefix.is_empty() {
        return Err("stable_prefix_text must be non-empty".to_string());
    }

    let unstable_suffix = input.unstable_suffix_text.trim();
    let prefix_locked = true;
    let latency_sla_met = !degraded && input.speech_to_caption_ms < 900;

    let rendered_caption = if unstable_suffix.is_empty() || degraded {
        stable_prefix.to_string()
    } else {
        format!("{stable_prefix} {unstable_suffix}")
    };

    let execution_mode = if degraded {
        "ses2_source_lang_captions_only".to_string()
    } else {
        "streaming_asr_subsecond_mt_overlay".to_string()
    };

    let mut hasher = Sha256::new();
    hasher.update(source_lang.as_bytes());
    hasher.update(b"|");
    hasher.update(target_lang.as_bytes());
    hasher.update(b"|");
    hasher.update([u8::from(prefix_locked)]);
    hasher.update(b"|");
    hasher.update([u8::from(latency_sla_met)]);
    hasher.update(b"|");
    hasher.update(rendered_caption.as_bytes());
    hasher.update(b"|");
    hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F67CaptionState {
        source_lang: source_lang.to_string(),
        target_lang: target_lang.to_string(),
        prefix_locked,
        latency_sla_met,
        rendered_caption,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_900ms_ephemeral_overlay_meets_sla_with_locked_prefix() {
        let input = F67Input {
            ephemeral_overlay: true,
            source_lang: "en-US".to_string(),
            target_lang: "es-ES".to_string(),
            speech_to_caption_ms: 420,
            stable_prefix_text: "Buenos dias".to_string(),
            unstable_suffix_text: "a todos".to_string(),
        };

        let state = evaluate_f67_translated_captions(&input, false).expect("should succeed");
        assert_eq!(state.source_lang, "en-US");
        assert_eq!(state.target_lang, "es-ES");
        assert!(state.prefix_locked);
        assert!(state.latency_sla_met);
        assert_eq!(state.rendered_caption, "Buenos dias a todos");
        assert_eq!(state.execution_mode, "streaming_asr_subsecond_mt_overlay");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_non_ephemeral_overlay() {
        let input = F67Input {
            ephemeral_overlay: false,
            source_lang: "en".to_string(),
            target_lang: "fr".to_string(),
            speech_to_caption_ms: 300,
            stable_prefix_text: "Bonjour".to_string(),
            unstable_suffix_text: String::new(),
        };

        let err = evaluate_f67_translated_captions(&input, false).expect_err("should fail");
        assert!(err.contains("ephemeral_overlay"));
    }

    #[test]
    fn latency_above_900ms_fails_sla() {
        let input = F67Input {
            ephemeral_overlay: true,
            source_lang: "en".to_string(),
            target_lang: "de".to_string(),
            speech_to_caption_ms: 950,
            stable_prefix_text: "Guten Tag".to_string(),
            unstable_suffix_text: "zusammen".to_string(),
        };

        let state = evaluate_f67_translated_captions(&input, false).expect("should succeed");
        assert!(state.prefix_locked);
        assert!(!state.latency_sla_met);
        assert_eq!(state.rendered_caption, "Guten Tag zusammen");
        assert_eq!(state.execution_mode, "streaming_asr_subsecond_mt_overlay");
    }
}
