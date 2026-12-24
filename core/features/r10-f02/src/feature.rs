use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F02Input {
    pub vad_threshold: f32,
    pub max_speakers: u8,
    pub frame_energies: Vec<f32>,
    #[serde(default)]
    pub queue_depth: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F02PipelineState {
    pub active_speech_frames: usize,
    pub total_frames: usize,
    pub speech_ratio: f32,
    pub assigned_speakers: Vec<String>,
    pub backpressure_state: String,
    pub execution_mode: String,
    pub frame_checksum: String,
}

pub fn evaluate_f02_pipeline(input: &F02Input, degraded: bool) -> Result<F02PipelineState, String> {
    if !input.vad_threshold.is_finite() || !(0.05..=0.95).contains(&input.vad_threshold) {
        return Err(format!(
            "vad_threshold must be finite and within 0.05..=0.95, got {}",
            input.vad_threshold
        ));
    }

    if !(1..=16).contains(&input.max_speakers) {
        return Err(format!(
            "max_speakers must be within 1..=16, got {}",
            input.max_speakers
        ));
    }

    if input.frame_energies.is_empty() || input.frame_energies.len() > 4096 {
        return Err(format!(
            "frame_energies length must be within 1..=4096, got {}",
            input.frame_energies.len()
        ));
    }

    let mut active_speech_frames = 0usize;
    let mut active_segments = 0usize;
    let mut in_speech = false;
    let mut hasher = Sha256::new();

    for (idx, &energy) in input.frame_energies.iter().enumerate() {
        if !energy.is_finite() || !(0.0..=1.0).contains(&energy) {
            return Err(format!(
                "frame_energies[{idx}] must be finite and within 0.0..=1.0, got {energy}"
            ));
        }

        let normalized = if energy == 0.0 { 0.0_f32 } else { energy };
        hasher.update(normalized.to_bits().to_le_bytes());

        if energy >= input.vad_threshold {
            active_speech_frames += 1;
            if !in_speech {
                active_segments += 1;
                in_speech = true;
            }
        } else {
            in_speech = false;
        }
    }

    let total_frames = input.frame_energies.len();
    let speech_ratio = active_speech_frames as f32 / total_frames as f32;

    let speaker_count = active_segments.min(usize::from(input.max_speakers));
    let assigned_speakers = (1..=speaker_count)
        .map(|i| format!("speaker_{i}"))
        .collect();

    let backpressure_state = if input.queue_depth > 500 {
        "shedding"
    } else if input.queue_depth > 100 {
        "throttled"
    } else {
        "nominal"
    }
    .to_string();

    let execution_mode = if degraded {
        "ses2_energy_fallback"
    } else {
        "silero_vad_diarization"
    }
    .to_string();

    let frame_checksum = hex::encode(hasher.finalize());

    Ok(F02PipelineState {
        active_speech_frames,
        total_frames,
        speech_ratio,
        assigned_speakers,
        backpressure_state,
        execution_mode,
        frame_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_vad_diarization_evaluation() {
        let input = F02Input {
            vad_threshold: 0.5,
            max_speakers: 2,
            frame_energies: vec![0.1, 0.6, 0.8, 0.2, 0.7, 0.1, 0.9, 0.5],
            queue_depth: 10,
        };

        let state = evaluate_f02_pipeline(&input, false).expect("valid input should succeed");
        assert_eq!(state.active_speech_frames, 5);
        assert_eq!(state.total_frames, 8);
        assert!((state.speech_ratio - 0.625).abs() < f32::EPSILON);
        assert_eq!(state.assigned_speakers, vec!["speaker_1", "speaker_2"]);
        assert_eq!(state.backpressure_state, "nominal");
        assert_eq!(state.execution_mode, "silero_vad_diarization");
        assert_eq!(state.frame_checksum.len(), 64);

        let repeated = evaluate_f02_pipeline(&input, false).expect("repeated call should succeed");
        assert_eq!(state, repeated);
    }

    #[test]
    fn test_invalid_threshold_and_empty_frames_rejected() {
        let bad_low = F02Input {
            vad_threshold: 0.04,
            max_speakers: 2,
            frame_energies: vec![0.5],
            queue_depth: 0,
        };
        assert!(evaluate_f02_pipeline(&bad_low, false).is_err());

        let bad_nan = F02Input {
            vad_threshold: f32::NAN,
            max_speakers: 2,
            frame_energies: vec![0.5],
            queue_depth: 0,
        };
        assert!(evaluate_f02_pipeline(&bad_nan, false).is_err());

        let bad_speakers = F02Input {
            vad_threshold: 0.5,
            max_speakers: 0,
            frame_energies: vec![0.5],
            queue_depth: 0,
        };
        assert!(evaluate_f02_pipeline(&bad_speakers, false).is_err());

        let empty_frames = F02Input {
            vad_threshold: 0.5,
            max_speakers: 2,
            frame_energies: Vec::new(),
            queue_depth: 0,
        };
        assert!(evaluate_f02_pipeline(&empty_frames, false).is_err());

        let out_of_range_sample = F02Input {
            vad_threshold: 0.5,
            max_speakers: 2,
            frame_energies: vec![0.2, 1.2],
            queue_depth: 0,
        };
        assert!(evaluate_f02_pipeline(&out_of_range_sample, false).is_err());
    }

    #[test]
    fn test_backpressure_and_degraded_mode() {
        let throttled_input = F02Input {
            vad_threshold: 0.4,
            max_speakers: 4,
            frame_energies: vec![0.0, 0.45, 0.0],
            queue_depth: 150,
        };
        let throttled =
            evaluate_f02_pipeline(&throttled_input, true).expect("throttled input should succeed");
        assert_eq!(throttled.backpressure_state, "throttled");
        assert_eq!(throttled.execution_mode, "ses2_energy_fallback");
        assert_eq!(throttled.assigned_speakers, vec!["speaker_1"]);

        let shedding_input = F02Input {
            vad_threshold: 0.4,
            max_speakers: 4,
            frame_energies: vec![0.0, 0.2, 0.3],
            queue_depth: 501,
        };
        let shedding =
            evaluate_f02_pipeline(&shedding_input, true).expect("shedding input should succeed");
        assert_eq!(shedding.backpressure_state, "shedding");
        assert_eq!(shedding.execution_mode, "ses2_energy_fallback");
        assert_eq!(shedding.active_speech_frames, 0);
        assert!(shedding.assigned_speakers.is_empty());
    }
}
