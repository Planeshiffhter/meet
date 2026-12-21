#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};

/// Feature R10-F49 — Far-Field Beamforming & Overlap Separation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F49Input {
    pub mic_array_channels: u8,
    pub max_overlap_speakers: u8,
    pub overlap_wer_reduction_pct: f64,
    pub offload_target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F49BeamformState {
    pub mic_array_channels: u8,
    pub separated_streams: u8,
    pub overlap_sla_met: bool,
    pub offload_target: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f49_beamforming(
    input: &F49Input,
    degraded: bool,
) -> Result<F49BeamformState, String> {
    if !(2..=16).contains(&input.mic_array_channels) {
        return Err("mic_array_channels must be between 2 and 16".to_string());
    }
    if !(2..=4).contains(&input.max_overlap_speakers) {
        return Err("max_overlap_speakers must be between 2 and 4".to_string());
    }
    if !input.overlap_wer_reduction_pct.is_finite()
        || !(0.0..=100.0).contains(&input.overlap_wer_reduction_pct)
    {
        return Err("overlap_wer_reduction_pct must be within 0.0..=100.0".to_string());
    }
    let offload = input.offload_target.trim().to_ascii_lowercase();
    if !matches!(offload.as_str(), "gpu" | "npu" | "cpu") {
        return Err("offload_target must be gpu, npu, or cpu".to_string());
    }

    let separated_streams = if degraded {
        1
    } else {
        input.max_overlap_speakers
    };
    let overlap_sla_met = !degraded && input.overlap_wer_reduction_pct >= 40.0;
    let execution_mode = if degraded {
        "ses2_single_beam_mvdr_fallback".to_string()
    } else {
        format!("mossformer2_mvdr_{offload}")
    };

    let state_checksum = sha256_hex(
        format!(
            "f49|{}|{}|{}|{execution_mode}",
            input.mic_array_channels, separated_streams, overlap_sla_met
        )
        .as_bytes(),
    );

    Ok(F49BeamformState {
        mic_array_channels: input.mic_array_channels,
        separated_streams,
        overlap_sla_met,
        offload_target: offload,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F50 — Millisecond Word-Alignment & Confidence SDK
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignedWord {
    pub word: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F50Input {
    pub words: Vec<AlignedWord>,
    pub alignment_precision_ms: f64,
    pub viterbi_beam_width: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F50AlignmentState {
    pub word_count: usize,
    pub mean_confidence: f64,
    pub precision_sla_met: bool,
    pub alignment_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f50_word_alignment(
    input: &F50Input,
    degraded: bool,
) -> Result<F50AlignmentState, String> {
    if input.words.is_empty() {
        return Err("words array must contain at least one aligned word".to_string());
    }
    if !(10..=200).contains(&input.viterbi_beam_width) {
        return Err("viterbi_beam_width must be between 10 and 200".to_string());
    }
    if !input.alignment_precision_ms.is_finite() || input.alignment_precision_ms <= 0.0 {
        return Err("alignment_precision_ms must be a positive finite number".to_string());
    }

    let mut prev_start = 0_u64;
    let mut conf_sum = 0.0_f64;
    let mut canonical = String::new();
    for (idx, w) in input.words.iter().enumerate() {
        if w.word.trim().is_empty() {
            return Err("word token cannot be empty".to_string());
        }
        if w.end_ms < w.start_ms {
            return Err(format!("word '{}' has end_ms < start_ms", w.word));
        }
        if idx > 0 && w.start_ms < prev_start {
            return Err(
                "word start_ms timestamps must be monotonically non-decreasing".to_string(),
            );
        }
        if !w.confidence.is_finite() || !(0.0..=1.0).contains(&w.confidence) {
            return Err(format!("word '{}' has invalid confidence score", w.word));
        }
        prev_start = w.start_ms;
        conf_sum += w.confidence;
        canonical.push_str(&format!("{}:{}-{}|", w.word.trim(), w.start_ms, w.end_ms));
    }

    let mean_confidence = conf_sum / (input.words.len() as f64);
    let precision_sla_met = !degraded && input.alignment_precision_ms <= 15.0;
    let execution_mode = if degraded {
        "ses2_coarse_utterance_alignment".to_string()
    } else {
        "ctc_forced_aligner_viterbi".to_string()
    };

    let alignment_digest_sha256 = sha256_hex(canonical.as_bytes());
    let state_checksum = sha256_hex(
        format!(
            "f50|{alignment_digest_sha256}|{}|{precision_sla_met}|{execution_mode}",
            input.viterbi_beam_width
        )
        .as_bytes(),
    );

    Ok(F50AlignmentState {
        word_count: input.words.len(),
        mean_confidence,
        precision_sla_met,
        alignment_digest_sha256,
        execution_mode,
        state_checksum,
    })
}
