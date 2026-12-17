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
pub(super) const ECAPA_FILE: &str = "ecapa_tdnn.onnx";
pub(super) const ECAPA_LEN: usize = 192;

#[derive(Clone, Copy)]
struct Artifact {
    name: &'static str,
    url: &'static str,
    bytes: usize,
    sha256: &'static str,
}

const WESPEAKER: Artifact = Artifact {
    name: MODEL_FILE,
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34.onnx",
    bytes: 26_534_404,
    sha256: "6928c40c3b5c695352998c261cb6f2250c4e52a991e324c0f63c2e10fe7c31f8",
};
const ECAPA: Artifact = Artifact {
    name: ECAPA_FILE,
    url: "https://raw.githubusercontent.com/calebtt/MinimalDiarization/748ba57302a8c12557f412e6b9d24c36ef501442/MinimalDiarization/ecapa_tdnn.onnx",
    bytes: 83_401_371,
    sha256: "31211c28ffc0b008c6a5117c2014e26353b32e26522c5d3414645933869310d4",
};
pub(super) const SAMPLE_RATE: usize = 16_000;
pub(super) const MIN_SECONDS: f64 = 2.0;
pub(super) const MAX_SECONDS: f64 = 4.0;
pub(super) const EMBEDDING_LEN: usize = 256;

pub(super) async fn download_model(path: &Path) -> Result<()> {
    for item in [WESPEAKER, ECAPA] {
        let target = path.with_file_name(item.name);
        let check = target.clone();
        if !tokio::task::spawn_blocking(move || read_verified_model(&check, item).is_ok()).await? {
            download_artifact(&target, item).await?;
        }
    }
    Ok(())
}

async fn download_artifact(path: &Path, item: Artifact) -> Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| anyhow!("Invalid speaker model path"))?;
    tokio::fs::create_dir_all(directory).await?;
    let mut response = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()?
        .get(item.url)
        .send()
        .await?
        .error_for_status()?;
    let temp = tempfile::NamedTempFile::new_in(directory)?;
    let mut file = tokio::fs::File::from_std(temp.reopen()?);
    let mut hash = Sha256::new();
    let mut bytes = 0;
    while let Some(chunk) = response.chunk().await? {
        bytes += chunk.len();
        if bytes > item.bytes {
            bail!("Unexpected speaker model size");
        }
        hash.update(&chunk);
        file.write_all(&chunk).await?;
    }
    if bytes != item.bytes || format!("{:x}", hash.finalize()) != item.sha256 {
        bail!("Speaker model checksum or size did not match");
    }
    file.flush().await?;
    drop(file);
    temp.persist(path)?;
    Ok(())
}

pub(super) async fn cached_model_is_valid(path: PathBuf) -> bool {
    tokio::task::spawn_blocking(move || {
        [WESPEAKER, ECAPA]
            .into_iter()
            .all(|item| read_verified_model(&path.with_file_name(item.name), item).is_ok())
    })
    .await
    .unwrap_or(false)
}

fn read_verified_model(path: &Path, item: Artifact) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() != item.bytes as u64 {
        bail!("Unexpected speaker model size");
    }
    let mut bytes = Vec::with_capacity(item.bytes);
    file.take((item.bytes + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() != item.bytes || format!("{:x}", Sha256::digest(&bytes)) != item.sha256 {
        bail!("Speaker model checksum or size did not match");
    }
    Ok(bytes)
}

pub(super) struct SpeakerModel {
    session: Session,
    features: LogMelFeatures,
    ecapa: Session,
    ecapa_features: EcapaFeatures,
}

impl SpeakerModel {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let bytes = read_verified_model(path, WESPEAKER)?;
        crate::ensure_onnx_runtime_available()?;
        Ok(Self {
            session: Session::builder()?
                .with_intra_threads(1)?
                .commit_from_memory(&bytes)?,
            features: LogMelFeatures::new(),
            ecapa: Session::builder()?
                .with_intra_threads(1)?
                .commit_from_memory(&read_verified_model(
                    &path.with_file_name(ECAPA_FILE),
                    ECAPA,
                )?)?,
            ecapa_features: EcapaFeatures::new(),
        })
    }

    pub(super) fn ecapa_embedding(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        if !has_usable_audio(samples) || samples.len() > MAX_SECONDS as usize * SAMPLE_RATE {
            bail!("ECAPA requires a bounded speech clip");
        }
        let values = self.ecapa_features.compute(samples)?;
        let tensor = Tensor::from_array((
            [1, values.len() / MEL_BINS, MEL_BINS],
            values.into_boxed_slice(),
        ))?;
        let result = self.ecapa.run(ort::inputs!["input" => tensor])?;
        let (_, values) = result["embedding"].try_extract_tensor::<f32>()?;
        let norm = values.iter().map(|x| x * x).sum::<f32>().sqrt();
        if values.len() != ECAPA_LEN || !norm.is_finite() || norm < f32::EPSILON {
            bail!("ECAPA returned an invalid embedding");
        }
        Ok(values.iter().map(|x| x / norm).collect())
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

// The SpeechBrain mel-spectrogram encoder uses a different front end from
// WeSpeaker. Periodic Hann, centered reflection, amplitude (not power),
// Slaney bands and per-utterance mean subtraction are part of its contract.
const ECAPA_FFT: usize = 1024;
const ECAPA_HOP: usize = 256;
struct EcapaFeatures {
    fft: Arc<dyn RealToComplex<f32>>,
    hann: [f32; ECAPA_FFT],
    filters: [Vec<(usize, f32)>; MEL_BINS],
}

impl EcapaFeatures {
    fn new() -> Self {
        let step = 6.4_f32.ln() / 27.0;
        let mel_max = 15.0 + 8.0_f32.ln() / step;
        let hz = |i: usize| {
            let m = mel_max * i as f32 / (MEL_BINS + 1) as f32;
            if m < 15.0 {
                m * 200.0 / 3.0
            } else {
                1000.0 * ((m - 15.0) * step).exp()
            }
        };
        let filters = std::array::from_fn(|m| {
            let (low, center, high) = (hz(m), hz(m + 1), hz(m + 2));
            (0..=ECAPA_FFT / 2)
                .filter_map(|bin| {
                    let f = (bin * SAMPLE_RATE) as f32 / ECAPA_FFT as f32;
                    let w = ((f - low) / (center - low)).min((high - f) / (high - center));
                    (w > 0.0).then_some((bin, w * 2.0 / (high - low)))
                })
                .collect()
        });
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(ECAPA_FFT),
            hann: std::array::from_fn(|i| {
                0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / ECAPA_FFT as f32).cos()
            }),
            filters,
        }
    }

    fn compute(&self, samples: &[f32]) -> Result<Vec<f32>> {
        if samples.len() <= ECAPA_FFT / 2 {
            bail!("Clip too short to reflect");
        }
        let mut input = self.fft.make_input_vec();
        let mut spectrum = self.fft.make_output_vec();
        let mut scratch = self.fft.make_scratch_vec();
        let frames = 1 + samples.len() / ECAPA_HOP;
        let mut out = Vec::with_capacity(frames * MEL_BINS);
        let mut sums = [0.0; MEL_BINS];
        for frame in 0..frames {
            for (i, x) in input.iter_mut().enumerate() {
                let pos = (frame * ECAPA_HOP + i).abs_diff(ECAPA_FFT / 2);
                let idx = if pos < samples.len() {
                    pos
                } else {
                    2 * (samples.len() - 1) - pos
                };
                *x = samples[idx] * self.hann[i];
            }
            self.fft
                .process_with_scratch(&mut input, &mut spectrum, &mut scratch)?;
            for (m, filter) in self.filters.iter().enumerate() {
                let sum: f32 = filter.iter().map(|(k, w)| spectrum[*k].norm() * w).sum();
                let value = sum.max(1e-5).ln();
                sums[m] += value;
                out.push(value);
            }
        }
        for frame in out.chunks_exact_mut(MEL_BINS) {
            for (value, sum) in frame.iter_mut().zip(sums) {
                *value -= sum / frames as f32;
            }
        }
        Ok(out)
    }
}
