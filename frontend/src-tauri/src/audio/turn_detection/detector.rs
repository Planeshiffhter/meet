use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use silero_rs::{VadConfig, VadSession};
use std::{collections::VecDeque, path::Path};

use super::model::{SmartTurn, CONTEXT_SAMPLES, SAMPLE_RATE};

const FRAME_MS: u64 = 30;
const FRAME_SAMPLES: usize = SAMPLE_RATE * FRAME_MS as usize / 1000;
pub(super) const MAX_CHUNK_SAMPLES: usize = SAMPLE_RATE / 10;
const MIN_VOICED_FRAMES: u64 = 4;
const PRE_ROLL_SAMPLES: usize = 4 * FRAME_SAMPLES;
const FIRST_CHECK_FRAMES: u64 = 2;
// A short quiet tail is only a scheduling hint. Limit speculative work
// to one attempt per 300 ms even on a rapid sequence of short pauses.
const TAIL_SAMPLES: usize = SAMPLE_RATE / 400; // 2.5 ms at 16 kHz
const PREPARE_INTERVAL: u64 = 300 / FRAME_MS;
pub(super) const DEFAULT_COMPLETION_THRESHOLD: f32 = 0.85;

// The text/intent provider can veto an early cut. It can never manufacture
// one or override the acoustic threshold. No transcript is sent or stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TurnIntent {
    #[default]
    Auto,
    Continuing,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TurnOptions {
    completion_threshold: f32,
    silence_timeout_ms: u64,
}

impl Default for TurnOptions {
    fn default() -> Self {
        Self {
            completion_threshold: DEFAULT_COMPLETION_THRESHOLD,
            silence_timeout_ms: 750,
        }
    }
}

impl TurnOptions {
    pub(super) fn validate(self) -> Result<Self, String> {
        if !(0.5..=0.99).contains(&self.completion_threshold)
            || !(400..=3000).contains(&self.silence_timeout_ms)
        {
            return Err("Use a completion threshold from 0.5 to 0.99 and a silence timeout from 400 to 3000 ms.".into());
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum EndReason {
    Semantic,
    SilenceTimeout,
    EndOfStream,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TurnBoundary {
    start_ms: u64,
    speech_end_ms: u64,
    decision_ms: u64,
    reason: EndReason,
    completion_probability: Option<f32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TurnChunkResult {
    next_sample: u64,
    turns: Vec<TurnBoundary>,
}

#[derive(Debug, PartialEq, Eq)]
enum FrameAction {
    Wait,
    Score,
    Timeout,
}

struct SpeechSpan {
    start_frame: u64,
    last_voiced_frame: u64,
    voiced_frames: u64,
}

#[derive(Default)]
struct TurnPolicy {
    options: TurnOptions,
    frame: u64,
    speech: Option<SpeechSpan>,
}

impl TurnPolicy {
    fn advance(&mut self, probability: f32) -> FrameAction {
        self.frame += 1;
        let speech_threshold = if self.speech.is_some() { 0.35 } else { 0.50 };
        if probability >= speech_threshold {
            let span = self.speech.get_or_insert(SpeechSpan {
                start_frame: self.frame - 1,
                last_voiced_frame: self.frame,
                voiced_frames: 0,
            });
            span.last_voiced_frame = self.frame;
            span.voiced_frames += 1;
            return FrameAction::Wait;
        }
        let Some(span) = &self.speech else {
            return FrameAction::Wait;
        };
        let quiet_frames = self.frame - span.last_voiced_frame;
        if span.voiced_frames < MIN_VOICED_FRAMES {
            if quiet_frames >= MIN_VOICED_FRAMES {
                self.speech = None;
            }
        } else if quiet_frames * FRAME_MS >= self.options.silence_timeout_ms {
            return FrameAction::Timeout;
        } else if quiet_frames == FIRST_CHECK_FRAMES {
            // More silence by itself can inflate Smart Turn's confidence.
            // Reassess after the speaker resumes and reaches a fresh pause.
            return FrameAction::Score;
        }
        FrameAction::Wait
    }

    fn finish(&mut self, samples: u64) -> Option<TurnBoundary> {
        if self.speech.as_ref()?.voiced_frames < MIN_VOICED_FRAMES {
            self.speech = None;
            return None;
        }
        let mut turn = self.complete(EndReason::EndOfStream, None)?;
        turn.decision_ms = samples / (SAMPLE_RATE as u64 / 1000);
        turn.speech_end_ms = turn.speech_end_ms.min(turn.decision_ms);
        Some(turn)
    }

    fn complete(&mut self, reason: EndReason, confidence: Option<f32>) -> Option<TurnBoundary> {
        self.speech.take().map(|span| TurnBoundary {
            start_ms: span.start_frame * FRAME_MS,
            speech_end_ms: span.last_voiced_frame * FRAME_MS,
            decision_ms: self.frame * FRAME_MS,
            reason,
            completion_probability: confidence,
        })
    }
}

fn activity(frame: &[f32], silero: f32) -> f32 {
    // A fully quiet input frame cannot contain voiced speech even if
    // Silero's recurrent state still reports the preceding syllable.
    if frame.iter().all(|v| v.abs() <= super::model::QUIET) {
        0.0
    } else {
        silero
    }
}

pub(super) struct TurnDetector {
    silero: VadSession,
    smart_turn: Option<SmartTurn>,
    pending_score: Option<f32>,
    next_prepare_frame: u64,
    hold_pause: bool,
    policy: TurnPolicy,
    history: VecDeque<f32>,
    pending: Vec<f32>,
    next_sample: u64,
    failed: bool,
}

impl TurnDetector {
    pub(super) fn open(path: &Path, options: TurnOptions) -> Result<Self> {
        let smart_turn = SmartTurn::open(path)?;
        let config = VadConfig {
            sample_rate: SAMPLE_RATE,
            ..VadConfig::default()
        };
        Ok(Self {
            // Silero runs before every Smart Turn evaluation. Avoid spinning
            // a second worker pool on short 30 ms audio frames.
            silero: VadSession::new_single_threaded(config)?,
            smart_turn: Some(smart_turn),
            pending_score: None,
            next_prepare_frame: 0,
            hold_pause: false,
            policy: TurnPolicy {
                options,
                ..TurnPolicy::default()
            },
            history: VecDeque::with_capacity(CONTEXT_SAMPLES),
            pending: Vec::with_capacity(FRAME_SAMPLES + MAX_CHUNK_SAMPLES),
            next_sample: 0,
            failed: false,
        })
    }

    pub(super) fn ingest(
        &mut self,
        start_sample: u64,
        samples: &[f32],
    ) -> Result<TurnChunkResult, String> {
        self.ingest_with_intent(start_sample, samples, TurnIntent::Auto)
    }

    pub(super) fn ingest_with_intent(
        &mut self,
        start_sample: u64,
        samples: &[f32],
        intent: TurnIntent,
    ) -> Result<TurnChunkResult, String> {
        if self.failed {
            return Err("Close and restart this stream after the audio processing error.".into());
        }
        if start_sample != self.next_sample {
            return Err(format!("Expected audio at sample {}.", self.next_sample));
        }
        let mut pending = std::mem::take(&mut self.pending);
        pending.extend_from_slice(samples);
        let mut turns = Vec::new();
        let complete = pending.len() / FRAME_SAMPLES * FRAME_SAMPLES;
        for frame in pending[..complete].chunks_exact(FRAME_SAMPLES) {
            match self.process_frame(frame, intent) {
                Ok(turn) => turns.extend(turn),
                Err(_) => {
                    self.failed = true;
                    self.history.clear();
                    return Err(
                        "Silero could not analyze this stream. Close and restart turn detection."
                            .into(),
                    );
                }
            }
        }
        pending.drain(..complete);
        self.pending = pending;
        self.next_sample += samples.len() as u64;
        Ok(TurnChunkResult {
            next_sample: self.next_sample,
            turns,
        })
    }

    pub(super) fn finish(&mut self, start_sample: u64) -> Result<TurnChunkResult, String> {
        // Validate the cursor before touching buffered PCM. Padding is only for
        // Silero and must never count as observed silence or advance the cursor.
        let mut result = self.ingest(start_sample, &[])?;
        if !self.pending.is_empty() {
            let mut frame = [0.0; FRAME_SAMPLES];
            frame[..self.pending.len()].copy_from_slice(&self.pending);
            self.pending.clear();
            if self.analyze(&frame).is_err() {
                self.failed = true;
                self.history.clear();
                return Err("Silero could not analyze the last frame. Close the stream.".into());
            }
        }
        result.turns.extend(self.policy.finish(self.next_sample));
        self.history.clear();
        Ok(result)
    }

    fn analyze(&mut self, frame: &[f32]) -> Result<FrameAction> {
        // Silero forward advances recurrent state without retaining the
        // audio buffer used by its transcription segmentation path.
        let output = self.silero.forward(frame.to_vec())?;
        let (_, probability) = output.try_extract_tensor::<f32>()?;
        let probability = probability
            .first()
            .copied()
            .filter(|p| (0.0..=1.0).contains(p))
            .ok_or_else(|| anyhow!("Invalid Silero speech probability"))?;
        Ok(self.policy.advance(activity(frame, probability)))
    }

    fn process_frame(&mut self, frame: &[f32], intent: TurnIntent) -> Result<Option<TurnBoundary>> {
        let action = self.analyze(frame)?;
        let capacity = if self.policy.speech.is_some() {
            CONTEXT_SAMPLES
        } else {
            PRE_ROLL_SAMPLES
        };
        let excess = (self.history.len() + frame.len()).saturating_sub(capacity);
        self.history.drain(..excess);
        self.history.extend(frame);

        let candidate = self.pending_score.take();
        let first_quiet = self.policy.speech.as_ref().is_some_and(|span| {
            span.voiced_frames >= MIN_VOICED_FRAMES
                && self.policy.frame == span.last_voiced_frame + 1
        });
        let hold = intent == TurnIntent::Continuing;
        let veto = std::mem::replace(&mut self.hold_pause, first_quiet && hold) || hold;
        // The normal VAD and intent policy still confirms both quiet
        // frames. A tail prediction survives only uninterrupted silence.
        let silent = frame
            .iter()
            .all(|sample| sample.abs() <= super::model::QUIET);
        if first_quiet && silent && !hold {
            self.pending_score = candidate.or_else(|| self.score());
        } else if !hold
            && !silent
            && self.policy.frame >= self.next_prepare_frame
            && self.policy.speech.as_ref().is_some_and(|span| {
                span.voiced_frames >= MIN_VOICED_FRAMES
                    && span.last_voiced_frame == self.policy.frame
            })
            && frame[FRAME_SAMPLES - TAIL_SAMPLES..]
                .iter()
                .all(|v| v.abs() <= super::model::QUIET)
        {
            self.next_prepare_frame = self.policy.frame + PREPARE_INTERVAL;
            // Match the exact context at the next frame. The model trims
            // trailing silence. Reserve room for the frame that would evict
            // the oldest audio from the eight-second window.
            let history = self.history.make_contiguous();
            let start = history
                .len()
                .saturating_sub(CONTEXT_SAMPLES - FRAME_SAMPLES);
            if let Some(model) = &mut self.smart_turn {
                match model.probability(&history[start..]) {
                    Ok(score) => self.pending_score = Some(score),
                    Err(_) => {
                        log::warn!("Early turn scoring failed. Retrying on confirmed silence.")
                    }
                }
            }
        }
        let boundary = match action {
            FrameAction::Score if veto => None,
            FrameAction::Score => {
                let confidence = candidate.filter(|_| silent).or_else(|| self.score());
                if confidence.is_some_and(|p| p >= self.policy.options.completion_threshold) {
                    self.policy.complete(EndReason::Semantic, confidence)
                } else {
                    None
                }
            }
            FrameAction::Timeout => self.policy.complete(EndReason::SilenceTimeout, None),
            FrameAction::Wait => None,
        };
        if boundary.is_some() {
            self.history.clear();
        }
        Ok(boundary)
    }

    fn score(&mut self) -> Option<f32> {
        let model = self.smart_turn.as_mut()?;
        match model.probability(self.history.make_contiguous()) {
            Ok(confidence) => Some(confidence),
            Err(_) => {
                log::warn!(
                    "Smart Turn inference failed. Using the silence timeout for this stream."
                );
                self.smart_turn = None;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_frames_do_not_inherit_confidence_from_the_previous_syllable() {
        let mut policy = TurnPolicy::default();
        let mut frame = [0.0; FRAME_SAMPLES];
        frame[FRAME_SAMPLES - 1] = 0.004;
        for _ in 0..4 {
            assert_eq!(policy.advance(activity(&frame, 0.9)), FrameAction::Wait);
        }
        frame.fill(0.0);
        assert_eq!(policy.advance(activity(&frame, 0.95)), FrameAction::Wait);
        assert_eq!(policy.advance(activity(&frame, 0.90)), FrameAction::Score);
        let span = policy.speech.unwrap();
        assert_eq!(span.voiced_frames, 4);
        assert_eq!(span.last_voiced_frame, 4);
        frame[0] = 0.1;
        assert_eq!(activity(&frame, 0.02), 0.02);
    }

    #[test]
    fn end_of_stream_keeps_a_partial_tail_without_inventing_time_or_repeating_speech() {
        let mut policy = TurnPolicy::default();
        for _ in 0..5 {
            policy.advance(0.9);
        }
        let end = (4 * FRAME_SAMPLES + 80) as u64;
        let turn = policy.finish(end).unwrap();
        assert_eq!(
            (turn.start_ms, turn.speech_end_ms, turn.decision_ms),
            (0, 125, 125)
        );
        assert_eq!(turn.reason, EndReason::EndOfStream);
        assert!(turn.completion_probability.is_none());
        assert!(policy.finish(end).is_none());
        policy.advance(0.9);
        assert!(policy.finish(end + FRAME_SAMPLES as u64).is_none());
    }

    #[test]
    fn checks_after_two_quiet_frames_and_keeps_a_hesitation_open() {
        let mut policy = TurnPolicy::default();
        for _ in 0..5 {
            assert_eq!(policy.advance(0.9), FrameAction::Wait);
        }
        assert_eq!(policy.advance(0.01), FrameAction::Wait);
        assert_eq!(policy.advance(0.01), FrameAction::Score);
        assert_eq!(policy.advance(0.9), FrameAction::Wait);
        assert_eq!(policy.advance(0.01), FrameAction::Wait);
        assert_eq!(policy.advance(0.01), FrameAction::Score);
        let turn = policy.complete(EndReason::Semantic, Some(0.91)).unwrap();
        assert_eq!(turn.start_ms, 0);
        assert_eq!(turn.speech_end_ms, 240);
        assert_eq!(turn.decision_ms - turn.speech_end_ms, 60);
        assert!(policy.speech.is_none());
    }

    #[test]
    fn ignores_brief_noise_and_ends_long_silence_once() {
        let mut policy = TurnPolicy::default();
        policy.advance(0.9);
        assert!((0..4).all(|_| policy.advance(0.01) == FrameAction::Wait));
        assert!(policy.speech.is_none());

        for _ in 0..4 {
            policy.advance(0.9);
        }
        assert_eq!(policy.advance(0.01), FrameAction::Wait);
        assert_eq!(policy.advance(0.01), FrameAction::Score);
        assert!((0..22).all(|_| policy.advance(0.01) == FrameAction::Wait));
        assert_eq!(policy.advance(0.01), FrameAction::Timeout);
        let boundary = policy.complete(EndReason::SilenceTimeout, None).unwrap();
        assert_eq!(boundary.start_ms, 150);
        assert_eq!(boundary.decision_ms - boundary.speech_end_ms, 750);
        assert!((0..30).all(|_| policy.advance(0.01) == FrameAction::Wait));
    }

    #[cfg(feature = "smart-turn-model-tests")]
    #[test]
    fn single_worker_preserves_silero_decisions_across_speech_and_silence() {
        crate::ensure_onnx_runtime_available().unwrap();
        let folder = std::path::PathBuf::from(std::env::var_os("MEET_TURN_TEST_DIR").unwrap());
        let config = VadConfig {
            sample_rate: SAMPLE_RATE,
            ..VadConfig::default()
        };
        let score = |vad: &mut VadSession, frame: &[f32]| {
            let output = vad.forward(frame.to_vec()).unwrap();
            let (_, values) = output.try_extract_tensor::<f32>().unwrap();
            values[0]
        };
        for fixture in ["finished.f32", "unfinished.f32"] {
            let audio = std::fs::read(folder.join(fixture)).unwrap();
            let mut pcm: Vec<_> = audio
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .collect();
            pcm.resize(pcm.len() + SAMPLE_RATE, 0.0);
            let mut standard = VadSession::new(config).unwrap();
            let mut serial = VadSession::new_single_threaded(config).unwrap();
            let mut speech = 0;
            let mut quiet = 0;
            for frame in pcm.chunks_exact(FRAME_SAMPLES) {
                let expected = score(&mut standard, frame);
                let actual = score(&mut serial, frame);
                assert!(
                    (actual - expected).abs() < 1e-4,
                    "{fixture}: {actual} vs {expected}"
                );
                for threshold in [0.35, 0.50] {
                    assert_eq!(actual >= threshold, expected >= threshold);
                }
                if actual >= 0.50 {
                    speech += 1;
                } else if actual < 0.35 {
                    quiet += 1;
                }
            }
            assert!(
                speech >= 4 && quiet >= 2,
                "missing speech or pause in {fixture}"
            );
        }
    }

    #[cfg(feature = "smart-turn-model-tests")]
    #[test]
    fn a_scored_voice_tail_still_requires_two_quiet_frames_and_no_veto() {
        let folder = std::path::PathBuf::from(std::env::var_os("MEET_TURN_TEST_DIR").unwrap());
        let audio = std::fs::read(folder.join("finished.f32")).unwrap();
        let mut samples: Vec<f32> = audio
            .chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
            .collect();
        let end = samples
            .iter()
            .rposition(|v| v.abs() > super::super::model::QUIET)
            .unwrap()
            + 1;
        let cursor = end.div_ceil(FRAME_SAMPLES) * FRAME_SAMPLES;
        samples.resize(cursor, 0.0);
        let quiet = [0.; FRAME_SAMPLES];
        let prepare = || {
            let mut detector = TurnDetector::open(
                &folder.join(super::super::model::MODEL_FILE),
                TurnOptions::default(),
            )
            .unwrap();
            let mut start = 0;
            for chunk in samples.chunks_exact(FRAME_SAMPLES) {
                let result = detector.ingest(start, chunk).unwrap();
                assert!(result.turns.is_empty());
                start = result.next_sample;
            }
            assert_eq!(start, cursor as u64);
            let prepared = detector
                .pending_score
                .expect("score ready on last voiced frame");
            assert!(prepared >= DEFAULT_COMPLETION_THRESHOLD);
            (detector, start, prepared)
        };
        for veto in [None, Some(0), Some(1)] {
            let (mut detector, mut start, prepared) = prepare();
            for index in 0..2 {
                let intent = if veto == Some(index) {
                    TurnIntent::Continuing
                } else {
                    TurnIntent::Auto
                };
                let result = detector.ingest_with_intent(start, &quiet, intent).unwrap();
                start = result.next_sample;
                if index == 1 && veto.is_none() {
                    assert_eq!(result.turns.len(), 1);
                    let turn = &result.turns[0];
                    assert_eq!(turn.reason, EndReason::Semantic);
                    assert_eq!(turn.completion_probability, Some(prepared));
                    assert_eq!(turn.decision_ms - turn.speech_end_ms, 60);
                } else {
                    assert!(result.turns.is_empty());
                }
            }
            assert!(detector.pending_score.is_none());
        }

        // Repeating the voiced tail invalidates the old score. The cooldown
        // also prevents a second speculative decode on the very next frame.
        let (mut detector, start, _) = prepare();
        let next_allowed = detector.next_prepare_frame;
        let resumed = detector
            .ingest(start, &samples[cursor - FRAME_SAMPLES..])
            .unwrap();
        assert!(resumed.turns.is_empty());
        assert!(detector.pending_score.is_none());
        assert_eq!(detector.next_prepare_frame, next_allowed);
        assert!(next_allowed > detector.policy.frame);
    }

    #[cfg(feature = "smart-turn-model-tests")]
    #[test]
    fn silero_and_smart_turn_distinguish_a_completed_turn_from_a_hesitation() {
        let folder = std::path::PathBuf::from(std::env::var_os("MEET_TURN_TEST_DIR").unwrap());
        let check = |stem: &str, intent: TurnIntent| {
            let audio = std::fs::read(folder.join(format!("{stem}.f32"))).unwrap();
            let mut samples: Vec<f32> = audio
                .chunks_exact(4)
                .map(|value| f32::from_le_bytes(value.try_into().unwrap()))
                .collect();
            samples.resize(samples.len() + SAMPLE_RATE, 0.0);
            let mut detector = TurnDetector::open(
                &folder.join(super::super::model::MODEL_FILE),
                TurnOptions::default(),
            )
            .unwrap();
            let mut start = 0;
            let mut turns = Vec::new();
            for chunk in samples.chunks(503) {
                let result = detector.ingest_with_intent(start, chunk, intent).unwrap();
                assert_eq!(result.next_sample, start + chunk.len() as u64);
                start = result.next_sample;
                turns.extend(result.turns);
            }
            assert_eq!(turns.len(), 1);
            turns.pop().unwrap()
        };
        let finished = check("finished", TurnIntent::Auto);
        let unfinished = check("unfinished", TurnIntent::Auto);
        let held = check("finished", TurnIntent::Continuing);
        assert_eq!(held.reason, EndReason::SilenceTimeout);
        assert_eq!(held.decision_ms - held.speech_end_ms, 750);
        assert!(held.completion_probability.is_none());
        assert_eq!(finished.reason, EndReason::Semantic, "{finished:?}");
        assert!(finished.completion_probability.unwrap() >= DEFAULT_COMPLETION_THRESHOLD);
        assert_eq!(finished.decision_ms - finished.speech_end_ms, 60);
        assert_eq!(unfinished.reason, EndReason::SilenceTimeout);
        assert_eq!(unfinished.decision_ms - unfinished.speech_end_ms, 750);
    }
}
