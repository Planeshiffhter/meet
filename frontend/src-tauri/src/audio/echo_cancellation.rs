use sonora::{config::EchoCanceller, AudioProcessing, Config, StreamConfig};

pub(super) const SAMPLE_RATE: u32 = 48_000;
pub(super) const FRAME_SAMPLES: usize = SAMPLE_RATE as usize / 100;
// Keep processing ring-out after playback stops. A newly padded or silent
// reference should not otherwise change the microphone-only signal.
const RENDER_TAIL_FRAMES: u8 = 30;

/// AEC3 state belongs to one recording. The aligned system stream is the
/// render reference, and only the microphone stream is modified.
pub(super) struct RecordingEchoCanceller {
    processor: AudioProcessing,
    neural: Option<super::echo_neural::DoubleTalkGuard>,
    clock: super::echo_drift::RenderClock,
    render_output: [f32; FRAME_SAMPLES],
    mic_output: [f32; FRAME_SAMPLES],
    render_tail: u8,
}

impl RecordingEchoCanceller {
    pub(super) fn new() -> anyhow::Result<Self> {
        let stream = StreamConfig::new(SAMPLE_RATE, 1);
        let processor = AudioProcessing::builder()
            .config(Config {
                echo_canceller: Some(EchoCanceller::default()),
                ..Default::default()
            })
            .capture_config(stream)
            .render_config(stream)
            .build();
        Ok(Self {
            processor,
            neural: Some(super::echo_neural::DoubleTalkGuard::new()?),
            clock: super::echo_drift::RenderClock::new(),
            render_output: [0.0; FRAME_SAMPLES],
            mic_output: [0.0; FRAME_SAMPLES],
            render_tail: 0,
        })
    }

    pub(super) fn process_window(
        &mut self,
        mic: &mut [f32],
        system: &[f32],
    ) -> Result<(), sonora::Error> {
        // AEC3's delay estimator and double-talk detector see each paired 10 ms
        // frame. A partial final window is passed through without padding.
        for (mic, render) in mic
            .chunks_exact_mut(FRAME_SAMPLES)
            .zip(system.chunks_exact(FRAME_SAMPLES))
        {
            if render.iter().any(|&sample| sample != 0.0) {
                self.render_tail = RENDER_TAIL_FRAMES;
            }
            let mut reference = [0.0; FRAME_SAMPLES];
            self.clock.align(mic, render, &mut reference);
            self.processor
                .process_render_f32(&[&reference], &mut [&mut self.render_output])?;
            self.processor
                .process_capture_f32(&[mic], &mut [&mut self.mic_output])?;
            if let Some(guard) = &mut self.neural {
                if let Err(error) = guard.process(mic, &reference, &mut self.mic_output) {
                    log::warn!("Neural double-talk guard failed. Continuing with AEC3: {error}");
                    self.neural = None;
                }
            }
            if self.render_tail > 0 && mic.iter().any(|&sample| sample != 0.0) {
                mic.copy_from_slice(&self.mic_output);
            }
            self.render_tail = self.render_tail.saturating_sub(1);
        }
        Ok(())
    }
}

fn shaped_noise(seed: u32, count: usize) -> Vec<f32> {
    let mut state = seed;
    let mut filtered = 0.0;
    (0..count)
        .map(|index| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (state >> 8) as f32 / 8_388_608.0 - 1.0;
            filtered = 0.7 * filtered + 0.3 * white;
            let envelope = 0.4 + 0.2 * (index as f32 / 3_901.0).sin();
            filtered * envelope
        })
        .collect()
}

#[derive(serde::Serialize)]
pub(crate) struct EchoMeasurement {
    sample_rate_hz: u32,
    erle_db: f64,
    frame_latency_ms: f64,
    clock_drift_ppm: i32,
    double_talk_guard_enabled: bool,
}

/// Exercise a new copy of the recording DSP on reproducible reference PCM.
/// No device input, output, recording buffers or transcript are accessed.
pub(crate) fn measure_reference(cancelled: impl Fn() -> bool) -> anyhow::Result<EchoMeasurement> {
    let rate = SAMPLE_RATE as usize;
    let render = shaped_noise(7, 9 * rate + 7);
    let mut capture = vec![0.0; render.len()];
    for (delay, gain) in [(2_213, 0.55), (2_647, 0.23), (3_318, -0.09)] {
        for (mic, far) in capture[delay..].iter_mut().zip(&render) {
            *mic += far * gain;
        }
    }
    let power = |samples: &[f32]| samples.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
    let signal = 6 * rate..9 * rate;
    let before = power(&capture[signal.clone()]);
    let tail = capture[9 * rate..].to_vec();
    let mut processor = RecordingEchoCanceller::new()?;
    let mut timings = Vec::with_capacity(900);
    for (mic, system) in capture
        .chunks_mut(FRAME_SAMPLES)
        .zip(render.chunks(FRAME_SAMPLES))
    {
        anyhow::ensure!(!cancelled(), "Recording is active");
        let start = std::time::Instant::now();
        processor.process_window(mic, system)?;
        if mic.len() == FRAME_SAMPLES {
            timings.push(start.elapsed());
        }
    }
    anyhow::ensure!(capture[9 * rate..] == tail, "Final samples changed");
    let after = power(&capture[signal]);
    let erle_db = 10.0 * (before / after).log10();
    timings.sort_unstable();
    let frame_latency_ms = timings[timings.len() * 95 / 100].as_secs_f64() * 1000.0;
    anyhow::ensure!(
        erle_db.is_finite() && erle_db >= 0.0 && frame_latency_ms > 0.0,
        "Invalid measurement"
    );
    Ok(EchoMeasurement {
        sample_rate_hz: SAMPLE_RATE,
        erle_db,
        frame_latency_ms,
        clock_drift_ppm: processor.clock.correction_ppm(),
        double_talk_guard_enabled: processor.neural.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_profile_uses_real_frames_and_honors_recording_preemption() {
        let measured = measure_reference(|| false).unwrap();
        eprintln!(
            "Reference ERLE {:.2} dB, p95 {:.3} ms, correction {} ppm",
            measured.erle_db, measured.frame_latency_ms, measured.clock_drift_ppm
        );
        assert_eq!(measured.sample_rate_hz, 48_000);
        assert!(measured.double_talk_guard_enabled);
        assert!(measured.erle_db >= 28.0);
        assert!(measured.clock_drift_ppm.unsigned_abs() <= 500);
        assert!(measured.frame_latency_ms > 0.0);
        if !cfg!(debug_assertions) {
            assert!(measured.frame_latency_ms < 10.0);
        }
        assert!(measure_reference(|| true).is_err());
    }

    #[test]
    fn preserves_missing_channels_and_partial_tail() {
        let mut processor = RecordingEchoCanceller::new().unwrap();
        let mut mic = vec![0.1; FRAME_SAMPLES + 7];
        processor
            .process_window(&mut mic, &[0.0; FRAME_SAMPLES])
            .unwrap();
        assert_eq!(mic, vec![0.1; FRAME_SAMPLES + 7]);

        let render = shaped_noise(1, FRAME_SAMPLES + 7);
        processor.process_window(&mut mic, &render).unwrap();
        assert_eq!(&mic[FRAME_SAMPLES..], &[0.1; 7]);
        let mut missing_mic = [0.0; FRAME_SAMPLES];
        processor.process_window(&mut missing_mic, &render).unwrap();
        assert_eq!(missing_mic, [0.0; FRAME_SAMPLES]);
    }

    #[test]
    fn reduces_delayed_playback_and_retains_independent_near_end() {
        let rate = SAMPLE_RATE as usize;
        let render = shaped_noise(7, 14 * rate);
        let near_end: Vec<f32> = (0..render.len())
            .map(|index| {
                let time = index as f32 / SAMPLE_RATE as f32;
                let phase = std::f32::consts::TAU * (171.0 * time + 0.8 * (7.0 * time).sin());
                let syllable = (18.0 * time).sin().max(0.0);
                syllable
                    * (0.20 * phase.sin() + 0.06 * (3.0 * phase).sin() + 0.04 * (6.0 * phase).sin())
            })
            .collect();
        let mut echo = vec![0.0; render.len()];
        for (delay, gain) in [(2_213, 0.55), (2_647, 0.23), (3_318, -0.09)] {
            for (mic, far) in echo[delay..].iter_mut().zip(&render) {
                *mic += far * gain;
            }
        }
        let mut mic = echo.clone();
        for (sample, voice) in mic[9 * rate..].iter_mut().zip(&near_end[9 * rate..]) {
            *sample += voice;
        }

        let mut processor = RecordingEchoCanceller::new().unwrap();
        let mut times = Vec::with_capacity(mic.len() / FRAME_SAMPLES);
        let started = std::time::Instant::now();
        for (mic, render) in mic
            .chunks_mut(FRAME_SAMPLES)
            .zip(render.chunks(FRAME_SAMPLES))
        {
            let frame_start = std::time::Instant::now();
            processor.process_window(mic, render).unwrap();
            times.push(frame_start.elapsed());
        }
        let elapsed = started.elapsed();
        assert!(processor.neural.is_some(), "DTLN failed during playback");
        times.sort_unstable();
        let p95 = times[times.len() * 95 / 100];
        eprintln!(
            "{} frame calls, p95 {p95:?}, p99 {:?}",
            times.len(),
            times[times.len() * 99 / 100]
        );
        if !cfg!(debug_assertions) {
            assert!(
                p95 < std::time::Duration::from_millis(10),
                "AEC missed the 10 ms frame budget"
            );
        }
        let power = |samples: &[f32]| samples.iter().map(|v| v * v).sum::<f32>();
        let echo_only = 6 * rate..9 * rate;
        let erle = 10.0 * (power(&echo[echo_only.clone()]) / power(&mic[echo_only])).log10();

        // Internal filter-bank latency is less than one frame. Use the best
        // correlation over that range instead of penalizing the fixed delay.
        let voice = &near_end[10 * rate..13 * rate];
        let voice_power = power(voice);
        let voice_gain = (0..FRAME_SAMPLES)
            .map(|delay| {
                mic[10 * rate + delay..13 * rate + delay]
                    .iter()
                    .zip(voice)
                    .map(|(output, input)| output * input)
                    .sum::<f32>()
                    / voice_power
            })
            .fold(0.0, f32::max);
        eprintln!(
            "synthetic ERLE {erle:.1} dB, near-end gain {voice_gain:.2}, mean CPU {:?} per frame",
            elapsed / 1_400
        );
        assert!(erle >= 28.0, "echo reduction was only {erle:.1} dB");
        assert!(
            voice_gain > 0.50,
            "double-talk attenuated near-end voice to {voice_gain:.2}"
        );
    }

    #[test]
    fn follows_independent_render_clock() {
        for ppm in [100.0, -100.0] {
            let n = 12 * SAMPLE_RATE as usize;
            let render = shaped_noise(10, n);
            let mut mic = Vec::with_capacity(n);
            for i in 0..n {
                // A 100 ppm mismatch adds almost 58 samples over this recording.
                let pos = i as f64 * (1.0 - ppm / 1_000_000.0) - 2213.0;
                let k = pos.max(0.0) as usize;
                let fractional = pos.fract() as f32;
                mic.push(if pos < 0.0 {
                    0.0
                } else {
                    0.55 * (render[k] + (render[k + 1] - render[k]) * fractional)
                });
            }
            let power = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>();
            let input = power(&mic[n / 2..]);
            let mut processor = RecordingEchoCanceller::new().unwrap();
            for (near, far) in mic
                .chunks_mut(60 * FRAME_SAMPLES)
                .zip(render.chunks(60 * FRAME_SAMPLES))
            {
                processor.process_window(near, far).unwrap();
            }
            let erle = 10.0 * (input / power(&mic[n / 2..])).log10();
            eprintln!("{ppm} ppm synthetic ERLE {erle:.1} dB");
            assert!(erle >= 28.0);
        }
    }
}
