use anyhow::{anyhow, bail, Result};
use ort::{
    session::{builder::GraphOptimizationLevel, Session},
    value::Tensor,
};
use realfft::{num_complex::Complex64, RealFftPlanner, RealToComplex};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path, sync::Arc, time::Duration};
use tokio::io::AsyncWriteExt;

pub(super) const MODEL_FILE: &str = "smart-turn-v3.2-cpu.onnx";
const MODEL_URL: &str = "https://raw.githubusercontent.com/pipecat-ai/pipecat/8ffe55125d16cd5260fb4decd8cab3857f5b2879/src/pipecat/audio/turn/smart_turn/data/smart-turn-v3.2-cpu.onnx";
const MODEL_SIZE: usize = 8_679_182;
const MODEL_SHA256: &str = "2bb026316b14a660486a75b1733cd3fbab8c2fd0314dc9af7be49f8cca967e4f";

pub(super) const SAMPLE_RATE: usize = 16_000;
pub(super) const CONTEXT_SAMPLES: usize = 8 * SAMPLE_RATE;
const FFT_SIZE: usize = 400;
const HOP: usize = 160;
pub(super) const QUIET: f32 = 0.001; // -60 dBFS
const MEL_BINS: usize = 80;
const FRAMES: usize = CONTEXT_SAMPLES / HOP;

pub(super) fn read_model(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::with_capacity(MODEL_SIZE);
    file.take(MODEL_SIZE as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() != MODEL_SIZE || format!("{:x}", Sha256::digest(&bytes)) != MODEL_SHA256 {
        bail!("Smart Turn model did not match the pinned size and SHA-256");
    }
    Ok(bytes)
}

pub(super) async fn download_model(path: &Path) -> Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| anyhow!("Invalid model location"))?;
    tokio::fs::create_dir_all(directory).await?;
    let mut response = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()?
        .get(MODEL_URL)
        .send()
        .await?
        .error_for_status()?;
    let temp = tempfile::NamedTempFile::new_in(directory)?;
    let mut file = tokio::fs::File::from_std(temp.reopen()?);
    let mut hash = Sha256::new();
    let mut size = 0;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len();
        if size > MODEL_SIZE {
            bail!("Smart Turn model response exceeded the pinned size");
        }
        hash.update(&chunk);
        file.write_all(&chunk).await?;
    }
    if size != MODEL_SIZE || format!("{:x}", hash.finalize()) != MODEL_SHA256 {
        bail!("Smart Turn model download failed verification");
    }
    file.flush().await?;
    drop(file);
    temp.persist(path)?;
    Ok(())
}

pub(super) struct SmartTurn {
    session: Session,
    features: WhisperFeatures,
}

impl SmartTurn {
    pub(super) fn open(path: &Path) -> Result<Self> {
        crate::ensure_onnx_runtime_available()?;
        let bytes = read_model(path)?;
        // The default AVX2 U8S8 path can saturate its intermediate sums.
        // Request the accurate quantized path on non-VNNI x86 CPUs as well.
        let session = Session::builder()?
            .with_config_entry("session.x64quantprecision", "1")?
            .with_intra_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(2)))?
            .with_optimization_level(GraphOptimizationLevel::Level3)?
            .commit_from_memory(&bytes)?;
        Ok(Self {
            session,
            features: WhisperFeatures::new(),
        })
    }

    pub(super) fn probability(&mut self, history: &[f32]) -> Result<f32> {
        let mels = self.features.compute(scoring_context(history))?;
        let tensor = Tensor::from_array(([1, MEL_BINS, FRAMES], mels.into_boxed_slice()))?;
        let output = self.session.run(ort::inputs!["input_features" => tensor])?;
        let (_, probabilities) = output[0].try_extract_tensor::<f32>()?;
        probabilities
            .first()
            .copied()
            .filter(|p| (0.0..=1.0).contains(p))
            .ok_or_else(|| anyhow!("Smart Turn did not return a completion probability"))
    }
}

// Silero may keep a turn open across several sentences. Use the latest
// phrase for prosody without changing the actual turn span or PCM cursor.
// Only split on sustained, nearly digital silence. A fan or background
// noise must not cause the input to be chopped into fragments.
fn scoring_context(samples: &[f32]) -> &[f32] {
    const PAUSE: usize = SAMPLE_RATE * 300 / 1000;
    const PRE_ROLL: usize = SAMPLE_RATE * 120 / 1000;
    let samples = &samples[samples.len().saturating_sub(CONTEXT_SAMPLES)..];
    let Some(last) = samples.iter().rposition(|v| v.abs() > QUIET) else {
        return samples;
    };
    // Right-align the last audible sample, including when the buffer ends
    // mid-hop. The amount of captured silence must not move FFT boundaries.
    let end = last + 1;
    let mut quiet = 0;
    for i in (0..last).rev() {
        if samples[i].abs() > QUIET {
            quiet = 0;
        } else {
            quiet += 1;
            if quiet == PAUSE {
                let onset = i + PAUSE;
                if last + 1 - onset >= PRE_ROLL {
                    return &samples[onset - PRE_ROLL..end];
                }
                break;
            }
        }
    }
    &samples[..end]
}

// Smart Turn v3.2 uses the Whisper 80-bin Slaney log-mel representation.
// Its input is the most recent eight seconds, left padded for short turns.
struct WhisperFeatures {
    fft: Arc<dyn RealToComplex<f64>>,
    pcm: Vec<f32>,
    input: Vec<f64>,
    spectrum: Vec<Complex64>,
    scratch: Vec<Complex64>,
    window: [f64; FFT_SIZE],
    filters: [Vec<(usize, f64)>; MEL_BINS],
}

impl WhisperFeatures {
    fn new() -> Self {
        let fft = RealFftPlanner::<f64>::new().plan_fft_forward(FFT_SIZE);
        let window = std::array::from_fn(|i| {
            0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / FFT_SIZE as f64).cos()
        });
        let log_step = 6.4_f64.ln() / 27.0;
        let top_mel = 15.0 + (8.0_f64).ln() / log_step;
        let hz = |i: usize| {
            let mel = top_mel * i as f64 / (MEL_BINS + 1) as f64;
            if mel < 15.0 {
                200.0 * mel / 3.0
            } else {
                1000.0 * ((mel - 15.0) * log_step).exp()
            }
        };
        let filters = std::array::from_fn(|i| {
            let (left, middle, right) = (hz(i), hz(i + 1), hz(i + 2));
            (0..=FFT_SIZE / 2)
                .filter_map(|bin| {
                    let freq = bin as f64 * SAMPLE_RATE as f64 / FFT_SIZE as f64;
                    let triangular =
                        ((freq - left) / (middle - left)).min((right - freq) / (right - middle));
                    (triangular > 0.0).then_some((bin, triangular * 2.0 / (right - left)))
                })
                .collect()
        });
        Self {
            pcm: vec![0.0; CONTEXT_SAMPLES],
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            filters,
        }
    }

    fn compute(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        let samples = &samples[samples.len().saturating_sub(CONTEXT_SAMPLES)..];
        let pad = CONTEXT_SAMPLES - samples.len();
        self.pcm[..pad].fill(0.0);
        self.pcm[pad..].copy_from_slice(samples);
        // Normalize in f32 as the pinned extractor does. Accumulate with
        // extra precision to avoid cancellation over 128,000 samples.
        let mean =
            (samples.iter().map(|&v| f64::from(v)).sum::<f64>() / CONTEXT_SAMPLES as f64) as f32;
        let variance = (self
            .pcm
            .iter()
            .map(|v| f64::from((v - mean).powi(2)))
            .sum::<f64>()
            / CONTEXT_SAMPLES as f64) as f32;
        let deviation = (variance + 1e-7).sqrt();
        for sample in &mut self.pcm {
            *sample = (*sample - mean) / deviation;
        }

        // The upstream feature extractor promotes the normalized waveform
        // to double precision for FFT, power and filterbank accumulation.
        let mut log_mels = vec![0.0; MEL_BINS * FRAMES];
        let mut peak = f64::NEG_INFINITY;
        let mut power = [0.0; FFT_SIZE / 2 + 1];
        // Windows wholly inside the left padding are identical, including
        // after waveform normalization and reflection at the left edge.
        let padded_frames = if pad > FFT_SIZE / 2 {
            (pad - FFT_SIZE / 2).div_ceil(HOP).min(FRAMES)
        } else {
            0
        };
        for frame in (0..1).chain(padded_frames.max(1)..FRAMES) {
            let left = (frame * HOP) as isize - FFT_SIZE as isize / 2;
            for (i, output) in self.input.iter_mut().enumerate() {
                let index = (left + i as isize).unsigned_abs();
                let reflected = if index < CONTEXT_SAMPLES {
                    index
                } else {
                    2 * (CONTEXT_SAMPLES - 1) - index
                };
                *output = f64::from(self.pcm[reflected]) * self.window[i];
            }
            self.fft.process_with_scratch(
                &mut self.input,
                &mut self.spectrum,
                &mut self.scratch,
            )?;
            for (value, fft) in power.iter_mut().zip(&self.spectrum) {
                *value = fft.norm_sqr();
            }
            for (mel, filter) in self.filters.iter().enumerate() {
                let energy = filter
                    .iter()
                    .map(|&(bin, weight)| weight * power[bin])
                    .sum::<f64>();
                let log = energy.max(1e-10).log10();
                log_mels[mel * FRAMES + frame] = log;
                peak = peak.max(log);
            }
        }
        for band in log_mels.chunks_exact_mut(FRAMES) {
            if padded_frames > 1 {
                let left = band[0];
                band[1..padded_frames].fill(left);
            }
            for mel in band {
                *mel = (mel.max(peak - 8.0) + 4.0) / 4.0;
            }
        }
        Ok(log_mels.into_iter().map(|value| value as f32).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_phrases_share_a_cursor_but_not_a_silence_dependent_score_input() {
        let mut audio = vec![0.35; 3200];
        audio.extend([0.0; 6400]);
        audio.extend([0.2; 3200]);
        let mut with_pause = audio.clone();
        with_pause.extend([0.0; 1600]);
        let context = scoring_context(&with_pause);
        assert_eq!(context, &with_pause[7680..12800]);
        for trailing in [0, 1, HOP - 1, HOP, HOP + 1, 480, 960] {
            assert_eq!(scoring_context(&with_pause[..12800 + trailing]), context);
        }
        let mut longer = with_pause.clone();
        longer.extend([0.0; 3200]);
        assert_eq!(scoring_context(&longer), context);
        assert_eq!(scoring_context(&audio), &audio[7680..]);
        audio[3200..9600].fill(0.005);
        assert_eq!(scoring_context(&audio), audio);
        audio[3200..6400].fill(0.0);
        assert_eq!(scoring_context(&audio), audio);
        assert!(scoring_context(&[]).is_empty());
        assert_eq!(scoring_context(&[0.0; 480]), &[0.0; 480]);
    }

    #[test]
    fn silence_has_the_expected_whisper_feature_floor() {
        let mels = WhisperFeatures::new().compute(&[0.0; 480]).unwrap();
        assert_eq!(mels.len(), MEL_BINS * FRAMES);
        assert!(mels.iter().all(|&value| value == -1.5));
    }

    #[test]
    #[ignore = "requires the pinned Smart Turn ONNX model and synthetic audio from MEET_TURN_TEST_DIR"]
    fn pinned_model_identifies_completed_and_unfinished_synthetic_speech() {
        let folder = std::path::PathBuf::from(std::env::var_os("MEET_TURN_TEST_DIR").unwrap());
        let mut model = SmartTurn::open(&folder.join(MODEL_FILE)).unwrap();
        let mut predict = |stem: &str| {
            let audio = std::fs::read(folder.join(format!("{stem}.f32"))).unwrap();
            let audio: Vec<f32> = audio
                .chunks_exact(4)
                .map(|pcm| f32::from_le_bytes(pcm.try_into().unwrap()))
                .collect();
            let started = std::time::Instant::now();
            let probability = model.probability(&audio).unwrap();
            eprintln!("{stem} {probability:.3} in {:?}", started.elapsed());
            probability
        };
        assert!(predict("finished") >= super::super::detector::DEFAULT_COMPLETION_THRESHOLD);
        assert!(predict("unfinished") < 0.5);
    }
}
