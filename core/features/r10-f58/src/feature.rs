use hex::encode as hex_encode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionSegment {
    pub speaker: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F58Input {
    pub output_format: String,
    pub max_chars_per_line: usize,
    pub processing_secs_per_hour: f64,
    pub segments: Vec<CaptionSegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F58CaptionState {
    pub output_format: String,
    pub cue_count: usize,
    pub wrapped_preview: String,
    pub speed_sla_met: bool,
    pub caption_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn format_timestamp(ms: u64, sep: char) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms % 3_600_000) / 60_000;
    let seconds = (ms % 60_000) / 1_000;
    let millis = ms % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02}{sep}{millis:03}")
}

fn wrap_text_lines(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;

    for word in text.split_whitespace() {
        let word_len = word.chars().count();

        if word_len > max_chars {
            if !current.is_empty() {
                lines.push(current);
                current = String::new();
                current_len = 0;
            }
            let mut chunk = String::new();
            let mut chunk_len = 0usize;
            for ch in word.chars() {
                if chunk_len == max_chars {
                    lines.push(chunk);
                    chunk = String::new();
                    chunk_len = 0;
                }
                chunk.push(ch);
                chunk_len += 1;
            }
            if !chunk.is_empty() {
                current = chunk;
                current_len = chunk_len;
            }
            continue;
        }

        if current.is_empty() {
            current.push_str(word);
            current_len = word_len;
        } else if current_len + 1 + word_len <= max_chars {
            current.push(' ');
            current.push_str(word);
            current_len += 1 + word_len;
        } else {
            lines.push(current);
            current = word.to_string();
            current_len = word_len;
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
}

fn sha256_hex(data: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data.as_bytes());
    hex_encode(hasher.finalize())
}

pub fn evaluate_f58_studio_captions(
    input: &F58Input,
    degraded: bool,
) -> Result<F58CaptionState, String> {
    let output_format = input.output_format.trim().to_ascii_lowercase();
    if output_format != "srt" && output_format != "vtt" {
        return Err(format!(
            "unsupported output_format '{output_format}'; expected 'srt' or 'vtt'"
        ));
    }

    if !(20..=42).contains(&input.max_chars_per_line) {
        return Err(format!(
            "max_chars_per_line {} out of range; expected 20..=42",
            input.max_chars_per_line
        ));
    }

    if !input.processing_secs_per_hour.is_finite() || input.processing_secs_per_hour <= 0.0 {
        return Err("processing_secs_per_hour must be finite and greater than 0.0".to_string());
    }

    if input.segments.is_empty() {
        return Err("segments must not be empty".to_string());
    }

    for (idx, seg) in input.segments.iter().enumerate() {
        if seg.speaker.trim().is_empty() {
            return Err(format!("segment {idx} has empty speaker"));
        }
        if seg.text.trim().is_empty() {
            return Err(format!("segment {idx} has empty text"));
        }
        if seg.end_ms <= seg.start_ms {
            return Err(format!(
                "segment {idx} has invalid timing: end_ms ({}) <= start_ms ({})",
                seg.end_ms, seg.start_ms
            ));
        }
    }

    let is_vtt = output_format == "vtt";
    let sep = if is_vtt { '.' } else { ',' };
    let mut wrapped_preview = String::new();
    if is_vtt {
        wrapped_preview.push_str("WEBVTT\n\n");
    }

    for (idx, seg) in input.segments.iter().enumerate() {
        if idx > 0 {
            wrapped_preview.push('\n');
        }
        if !is_vtt {
            wrapped_preview.push_str(&(idx + 1).to_string());
            wrapped_preview.push('\n');
        }
        let start = format_timestamp(seg.start_ms, sep);
        let end = format_timestamp(seg.end_ms, sep);
        wrapped_preview.push_str(&start);
        wrapped_preview.push_str(" --> ");
        wrapped_preview.push_str(&end);
        wrapped_preview.push('\n');

        let tagged = format!("{}: {}", seg.speaker.trim(), seg.text.trim());
        for line in wrap_text_lines(&tagged, input.max_chars_per_line) {
            wrapped_preview.push_str(&line);
            wrapped_preview.push('\n');
        }
    }

    let cue_count = input.segments.len();
    let speed_sla_met = !degraded && input.processing_secs_per_hour < 20.0;
    let execution_mode = if degraded {
        "ses2_single_track_srt_fallback"
    } else {
        "multitrack_ffmpeg_whisper_pipeline"
    }
    .to_string();

    let caption_digest_sha256 = sha256_hex(&wrapped_preview);
    let state_payload = format!(
        "{output_format}|{cue_count}|{speed_sla_met}|{caption_digest_sha256}|{execution_mode}"
    );
    let state_checksum = sha256_hex(&state_payload);

    Ok(F58CaptionState {
        output_format,
        cue_count,
        wrapped_preview,
        speed_sla_met,
        caption_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_segments() -> Vec<CaptionSegment> {
        vec![
            CaptionSegment {
                speaker: "Alice".to_string(),
                start_ms: 1_000,
                end_ms: 5_500,
                text: "Welcome everyone to our quarterly studio architecture review session today."
                    .to_string(),
            },
            CaptionSegment {
                speaker: "Bob".to_string(),
                start_ms: 6_000,
                end_ms: 9_250,
                text: "Multi-track Whisper captions stay synchronized across all speakers."
                    .to_string(),
            },
        ]
    }

    #[test]
    fn vtt_output_wraps_lines_and_meets_speed_sla() {
        let input = F58Input {
            output_format: "VTT".to_string(),
            max_chars_per_line: 42,
            processing_secs_per_hour: 14.5,
            segments: sample_segments(),
        };

        let state = evaluate_f58_studio_captions(&input, false).expect("valid vtt input");
        assert_eq!(state.output_format, "vtt");
        assert_eq!(state.cue_count, 2);
        assert!(state.speed_sla_met);
        assert_eq!(state.execution_mode, "multitrack_ffmpeg_whisper_pipeline");
        assert!(state.wrapped_preview.starts_with("WEBVTT\n\n"));
        assert_eq!(state.caption_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);

        for line in state.wrapped_preview.lines() {
            if line.is_empty() || line == "WEBVTT" || line.contains(" --> ") {
                continue;
            }
            assert!(line.chars().count() <= 42, "line exceeded 42 chars: {line}");
        }
    }

    #[test]
    fn rejects_invalid_format_or_excessive_wrap_width() {
        let bad_format = F58Input {
            output_format: "ass".to_string(),
            max_chars_per_line: 42,
            processing_secs_per_hour: 15.0,
            segments: sample_segments(),
        };
        assert!(evaluate_f58_studio_captions(&bad_format, false).is_err());

        let bad_wrap = F58Input {
            output_format: "srt".to_string(),
            max_chars_per_line: 43,
            processing_secs_per_hour: 15.0,
            segments: sample_segments(),
        };
        assert!(evaluate_f58_studio_captions(&bad_wrap, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_single_track_fallback() {
        let input = F58Input {
            output_format: "srt".to_string(),
            max_chars_per_line: 36,
            processing_secs_per_hour: 12.0,
            segments: sample_segments(),
        };

        let state = evaluate_f58_studio_captions(&input, true).expect("valid degraded input");
        assert_eq!(state.execution_mode, "ses2_single_track_srt_fallback");
        assert!(!state.speed_sla_met);
        assert_eq!(state.output_format, "srt");
        assert_eq!(state.cue_count, 2);
        assert_eq!(state.caption_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
