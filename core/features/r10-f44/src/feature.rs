#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Feature R10-F44 — Dynamic WFST/Trie Hotword Vocabulary Bias
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F44Input {
    pub hotwords: Vec<String>,
    pub logit_bias: f64,
    pub oov_wer_reduction_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F44HotwordState {
    pub normalized_hotwords: Vec<String>,
    pub applied_logit_bias: f64,
    pub wer_sla_met: bool,
    pub trie_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f44_hotword_bias(
    input: &F44Input,
    degraded: bool,
) -> Result<F44HotwordState, String> {
    if input.hotwords.is_empty() || input.hotwords.len() > 500 {
        return Err("hotwords must contain between 1 and 500 entries".to_string());
    }
    if !input.logit_bias.is_finite() || !(0.0..=5.0).contains(&input.logit_bias) {
        return Err("logit_bias must be strictly bounded within 0.0..=5.0".to_string());
    }
    if !input.oov_wer_reduction_pct.is_finite()
        || !(0.0..=100.0).contains(&input.oov_wer_reduction_pct)
    {
        return Err("oov_wer_reduction_pct must be within 0.0..=100.0".to_string());
    }

    let mut set = BTreeSet::new();
    for w in &input.hotwords {
        let trimmed = w.trim();
        if !trimmed.is_empty() {
            set.insert(trimmed.to_string());
        }
    }
    if set.is_empty() {
        return Err("hotwords must contain at least one non-empty term".to_string());
    }

    let normalized_hotwords: Vec<String> = set.into_iter().collect();
    let applied_logit_bias = if degraded { 0.0 } else { input.logit_bias };
    let wer_sla_met = !degraded && input.oov_wer_reduction_pct >= 65.0;
    let execution_mode = if degraded {
        "ses2_unweighted_dictionary_fallback".to_string()
    } else {
        "wfst_trie_bounded_logit_bias".to_string()
    };

    let trie_digest_sha256 = sha256_hex(
        format!(
            "f44|{}|{:.3}|{execution_mode}",
            normalized_hotwords.join(","),
            applied_logit_bias
        )
        .as_bytes(),
    );
    let state_checksum =
        sha256_hex(format!("f44_state|{trie_digest_sha256}|{wer_sla_met}").as_bytes());

    Ok(F44HotwordState {
        normalized_hotwords,
        applied_logit_bias,
        wer_sla_met,
        trie_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F45 — Real-Time Code-Switching Multilingual ASR
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F45Input {
    pub languages: Vec<String>,
    pub lookahead_ms: u32,
    pub hinglish_wer_pct: f64,
    pub sovereign_local_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F45CodeSwitchState {
    pub active_languages: Vec<String>,
    pub effective_lookahead_ms: u32,
    pub wer_sla_met: bool,
    pub lid_profile_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f45_code_switching(
    input: &F45Input,
    degraded: bool,
) -> Result<F45CodeSwitchState, String> {
    let mut lang_set = BTreeSet::new();
    for lang in &input.languages {
        let trimmed = lang.trim();
        if trimmed.len() >= 2 {
            lang_set.insert(trimmed.to_string());
        }
    }
    if lang_set.len() < 2 {
        return Err("code-switching ASR requires at least 2 distinct language tags".to_string());
    }
    if !(100..=1000).contains(&input.lookahead_ms) {
        return Err("lookahead_ms must be between 100 and 1000 ms".to_string());
    }
    if !input.hinglish_wer_pct.is_finite() || !(0.0..=100.0).contains(&input.hinglish_wer_pct) {
        return Err("hinglish_wer_pct must be within 0.0..=100.0".to_string());
    }

    let all_langs: Vec<String> = lang_set.into_iter().collect();
    let active_languages = if degraded {
        vec![all_langs[0].clone()]
    } else {
        all_langs
    };
    let effective_lookahead_ms = if degraded { 200 } else { input.lookahead_ms };
    let wer_sla_met = !degraded && input.hinglish_wer_pct < 9.0;
    let execution_mode = if degraded {
        "ses2_primary_language_mono_asr".to_string()
    } else if input.sovereign_local_only {
        "whisper_onnx_frame_lid_sovereign".to_string()
    } else {
        "whisper_onnx_frame_lid_hybrid".to_string()
    };

    let lid_profile_digest_sha256 = sha256_hex(
        format!(
            "f45|{}|{}|{execution_mode}",
            active_languages.join(","),
            effective_lookahead_ms
        )
        .as_bytes(),
    );
    let state_checksum =
        sha256_hex(format!("f45_state|{lid_profile_digest_sha256}|{wer_sla_met}").as_bytes());

    Ok(F45CodeSwitchState {
        active_languages,
        effective_lookahead_ms,
        wer_sla_met,
        lid_profile_digest_sha256,
        execution_mode,
        state_checksum,
    })
}
