use anyhow::{anyhow, bail, Result};
use ort::{session::Session, value::Tensor};
use realfft::{RealFftPlanner, RealToComplex};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::io::AsyncWriteExt;

pub(super) const MODEL_FILE: &str = "wespeaker_en_voxceleb_resnet34.onnx";
const MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34.onnx";
const MODEL_BYTES: usize = 26_534_404;
const MODEL_SHA256: &str = "6928c40c3b5c695352998c261cb6f2250c4e52a991e324c0f63c2e10fe7c31f8";
pub(super) const SAMPLE_RATE: usize = 16_000;
pub(super) const MIN_SECONDS: f64 = 2.0;
pub(super) const MAX_SECONDS: f64 = 4.0;
pub(super) const EMBEDDING_LEN: usize = 256;

pub(super) async fn download_model(path: &Path) -> Result<()> {
    if cached_model_is_valid(path.to_path_buf()).await {
        return Ok(());
    }
    let directory = path
        .parent()
        .ok_or_else(|| anyhow!("Invalid speaker model path"))?;
    tokio::fs::create_dir_all(directory).await?;
    let mut response = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()?
        .get(MODEL_URL)
        .send()
        .await?
        .error_for_status()?;
    let temp = tempfile::NamedTempFile::new_in(directory)?;
    let mut file = tokio::fs::File::from_std(temp.reopen()?);
    let mut hash = Sha256::new();
    let mut bytes = 0;
    while let Some(chunk) = response.chunk().await? {
        bytes += chunk.len();
        if bytes > MODEL_BYTES {
            bail!("Unexpected speaker model size");
        }
        hash.update(&chunk);
        file.write_all(&chunk).await?;
    }
    if bytes != MODEL_BYTES || format!("{:x}", hash.finalize()) != MODEL_SHA256 {
        bail!("Speaker model checksum or size did not match");
    }
    file.flush().await?;
    drop(file);
    temp.persist(path)?;
    Ok(())
}

pub(super) async fn cached_model_is_valid(path: PathBuf) -> bool {
    tokio::task::spawn_blocking(move || read_verified_model(&path).is_ok())
        .await
        .unwrap_or(false)
}

fn read_verified_model(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() != MODEL_BYTES as u64 {
        bail!("Unexpected speaker model size");
    }
    let mut bytes = Vec::with_capacity(MODEL_BYTES);
    file.take((MODEL_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() != MODEL_BYTES || format!("{:x}", Sha256::digest(&bytes)) != MODEL_SHA256 {
        bail!("Speaker model checksum or size did not match");
    }
    Ok(bytes)
}

pub(super) struct SpeakerModel {
    session: Session,
    features: LogMelFeatures,
}

impl SpeakerModel {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let bytes = read_verified_model(path)?;
        crate::ensure_onnx_runtime_available()?;
        Ok(Self {
            session: Session::builder()?
                .with_intra_threads(1)?
                .commit_from_memory(&bytes)?,
            features: LogMelFeatures::new(),
        })
    }

    pub(super) fn embed(&mut self, samples: &[f32]) -> Result<Option<Vec<f32>>> {
        if !has_usable_audio(samples) {
            return Ok(None);
        }
        let features = self.features.compute(samples)?;
        let frames = features.len() / MEL_BINS;
        let tensor = Tensor::from_array(([1, frames, MEL_BINS], features.into_boxed_slice()))?;
        let outputs = self.session.run(ort::inputs!["feats" => tensor])?;
        let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
        let length = values.iter().map(|value| value * value).sum::<f32>().sqrt();
        if values.len() != EMBEDDING_LEN || !length.is_finite() || length < f32::EPSILON {
            bail!("Speaker model returned an invalid embedding");
        }
        Ok(Some(values.iter().map(|value| value / length).collect()))
    }
}

fn has_usable_audio(samples: &[f32]) -> bool {
    if samples.len() < (MIN_SECONDS * SAMPLE_RATE as f64) as usize
        || samples.iter().any(|value| !value.is_finite())
    {
        return false;
    }
    // Exclude silence, DC offsets and isolated clicks. This is a signal floor,
    // not a guarantee that a clip contains one speaker.
    const BLOCK: usize = 400;
    let active = samples
        .chunks_exact(BLOCK)
        .filter(|block| {
            let mean = block.iter().sum::<f32>() / BLOCK as f32;
            block.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / BLOCK as f32 > 0.000_025
        })
        .count();
    active * BLOCK >= SAMPLE_RATE
}

const MEL_BINS: usize = 80;
const FRAME_LEN: usize = 400;
const FRAME_HOP: usize = 160;
const FFT_LEN: usize = 512;

// The pinned WeSpeaker model takes 80 Kaldi log-Mel bins at 16 kHz,
// using a 25 ms window, a 10 ms frame shift, and per-bin mean normalization.
struct LogMelFeatures {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    filters: Vec<Vec<(usize, f32)>>,
}

impl LogMelFeatures {
    fn new() -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(FFT_LEN);
        let window = (0..FRAME_LEN)
            .map(|sample| {
                let angle = std::f32::consts::TAU * sample as f32 / (FRAME_LEN - 1) as f32;
                (0.5 - 0.5 * angle.cos()).powf(0.85)
            })
            .collect();
        let mel = |hz: f32| 1127.0 * (1.0 + hz / 700.0).ln();
        let low = mel(20.0);
        let step = (mel(7600.0) - low) / (MEL_BINS + 1) as f32;
        let filters = (0..MEL_BINS)
            .map(|filter| {
                let center = low + step * (filter + 1) as f32;
                (0..FFT_LEN / 2)
                    .filter_map(|bin| {
                        let frequency = mel(bin as f32 * SAMPLE_RATE as f32 / FFT_LEN as f32);
                        let weight = 1.0 - (center - frequency).abs() / step;
                        (weight > 0.0).then_some((bin, weight))
                    })
                    .collect()
            })
            .collect();
        Self {
            fft,
            window,
            filters,
        }
    }

    fn compute(&self, samples: &[f32]) -> Result<Vec<f32>> {
        let mut input = self.fft.make_input_vec();
        let mut spectrum = self.fft.make_output_vec();
        let mut scratch = self.fft.make_scratch_vec();
        let mut features = Vec::with_capacity(samples.len() / FRAME_HOP * MEL_BINS);
        let mut means = [0.0; MEL_BINS];
        for frame in samples.windows(FRAME_LEN).step_by(FRAME_HOP) {
            let mean = frame.iter().sum::<f32>() / FRAME_LEN as f32;
            let mut previous = frame[0] - mean;
            input.fill(0.0);
            for (index, &sample) in frame.iter().enumerate() {
                let sample = sample - mean;
                input[index] = (sample - 0.97 * previous) * self.window[index] * 32768.0;
                previous = sample;
            }
            self.fft
                .process_with_scratch(&mut input, &mut spectrum, &mut scratch)?;
            for (index, filter) in self.filters.iter().enumerate() {
                let power = filter
                    .iter()
                    .map(|&(bin, weight)| spectrum[bin].norm_sqr() * weight)
                    .sum::<f32>();
                let log = power.max(f32::EPSILON).ln();
                features.push(log);
                means[index] += log;
            }
        }
        let frames = features.len() / MEL_BINS;
        if frames == 0 {
            bail!("Speaker embedding requires a complete feature frame");
        }
        for frame in features.chunks_exact_mut(MEL_BINS) {
            for (value, sum) in frame.iter_mut().zip(means) {
                *value -= sum / frames as f32;
            }
        }
        Ok(features)
    }
}
