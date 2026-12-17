//! A causal double-talk guard. The DTLN estimate controls residual attenuation,
//! never replaces microphone samples with the model's delayed 16 kHz output.
use anyhow::{ensure, Result};
use ort::{session::Session, value::TensorRef};
use realfft::{num_complex::Complex32, ComplexToReal, RealFftPlanner, RealToComplex};
use sha2::{Digest, Sha256};
use std::sync::Arc;

const WINDOW: usize = 512;
const HOP: usize = 128;
const BINS: usize = WINDOW / 2 + 1;
const TAPS: usize = 31;
const STAGE_1: &[u8] = include_bytes!("../../third-party/dtln-aec-128/model_128_1.onnx");
const STAGE_2: &[u8] = include_bytes!("../../third-party/dtln-aec-128/model_128_2.onnx");

struct Stage {
    session: Session,
    state: [f32; WINDOW],
}

impl Stage {
    fn open(bytes: &[u8], hash: &str) -> Result<Self> {
        ensure!(
            format!("{:x}", Sha256::digest(bytes)) == hash,
            "Invalid DTLN model"
        );
        let session = Session::builder()?
            .with_intra_threads(1)?
            .commit_from_memory(bytes)?;
        Ok(Self {
            session,
            state: [0.0; WINDOW],
        })
    }

    fn run<const N: usize>(&mut self, input: &mut [f32; N], render: &[f32; N]) -> Result<()> {
        // Both pinned graphs take signal, two LSTM layers' (h,c), render in that order.
        let mut signal = [0.0; N];
        {
            let results = self.session.run(ort::inputs![
                TensorRef::from_array_view(([1, 1, N], input.as_slice()))?,
                TensorRef::from_array_view(([1, 2, 128, 2], self.state.as_slice()))?,
                TensorRef::from_array_view(([1, 1, N], render.as_slice()))?
            ])?;
            let (_, estimate) = results["Identity"].try_extract_tensor::<f32>()?;
            let (_, memory) = results["Identity_1"].try_extract_tensor::<f32>()?;
            ensure!(
                estimate.len() == N
                    && memory.len() == WINDOW
                    && estimate.iter().chain(memory).all(|v| v.is_finite()),
                "Invalid DTLN output"
            );
            signal.copy_from_slice(estimate);
            self.state.copy_from_slice(memory);
        }
        *input = signal;
        Ok(())
    }
}

// Low-pass both 48 kHz inputs with the same delay before decimating by three.
struct Downsample {
    past: [f32; TAPS],
}
impl Downsample {
    fn sample(&mut self, input: &[f32], filter: &[f32; TAPS]) -> f32 {
        self.past.copy_within(3.., 0);
        self.past[TAPS - 3..].copy_from_slice(input);
        self.past.iter().zip(filter).map(|(x, w)| x * w).sum()
    }
}

pub(super) struct DoubleTalkGuard {
    spectral: Stage,
    temporal: Stage,
    filter: [f32; TAPS],
    capture: Downsample,
    playback: Downsample,
    mic: [f32; WINDOW],
    far: [f32; WINDOW],
    overlap: [f32; WINDOW],
    spectrum: [Complex32; BINS],
    fft: Arc<dyn RealToComplex<f32>>,
    ifft: Arc<dyn ComplexToReal<f32>>,
    scratch: Vec<Complex32>,
    offset: usize,
    clean_energy: f32,
    mic_energy: f32,
    gain: f32,
}

impl DoubleTalkGuard {
    pub(super) fn new() -> Result<Self> {
        crate::ensure_onnx_runtime_available()?;
        let mut plan = RealFftPlanner::<f32>::new();
        let fft = plan.plan_fft_forward(WINDOW);
        let ifft = plan.plan_fft_inverse(WINDOW);
        let scratch = vec![Complex32::default(); fft.get_scratch_len().max(ifft.get_scratch_len())];
        let mut filter: [f32; TAPS] = std::array::from_fn(|i| {
            let phase = std::f32::consts::PI * (i as f32 - (TAPS / 2) as f32);
            let sinc = if i == TAPS / 2 {
                1.0 / 3.0
            } else {
                (phase / 3.0).sin() / phase
            };
            sinc * (0.54 - 0.46 * (std::f32::consts::TAU * i as f32 / (TAPS - 1) as f32).cos())
        });
        let norm: f32 = filter.iter().sum();
        filter.iter_mut().for_each(|tap| *tap /= norm);
        Ok(Self {
            spectral: Stage::open(
                STAGE_1,
                "74e305de343423518d6a923b0ed82d1b35b4fae9e6ebce3f86b1338a0e8c9f4d",
            )?,
            temporal: Stage::open(
                STAGE_2,
                "c2419e12133ef310f3c22e55a5ee06e6bbc00073f2096764e5c93093c89ea606",
            )?,
            filter,
            capture: Downsample { past: [0.0; TAPS] },
            playback: Downsample { past: [0.0; TAPS] },
            mic: [0.0; WINDOW],
            far: [0.0; WINDOW],
            overlap: [0.0; WINDOW],
            spectrum: [Complex32::default(); BINS],
            fft,
            ifft,
            scratch,
            offset: 0,
            clean_energy: 0.0,
            mic_energy: 0.0,
            gain: 1.0,
        })
    }

    fn estimate(&mut self) -> Result<()> {
        let mut signal = self.mic;
        let mut playback = self.far;
        let mut reference = [Complex32::default(); BINS];
        self.fft
            .process_with_scratch(&mut signal, &mut self.spectrum, &mut self.scratch)?;
        self.fft
            .process_with_scratch(&mut playback, &mut reference, &mut self.scratch)?;
        let mut mask = self.spectrum.map(|value| value.norm());
        self.spectral
            .run(&mut mask, &reference.map(|value| value.norm()))?;
        for (bin, gain) in self.spectrum.iter_mut().zip(mask) {
            *bin *= gain / WINDOW as f32;
        }
        self.ifft
            .process_with_scratch(&mut self.spectrum, &mut signal, &mut self.scratch)?;
        self.temporal.run(&mut signal, &self.far)?;
        self.overlap.copy_within(HOP.., 0);
        self.overlap[WINDOW - HOP..].fill(0.0);
        for (value, block) in self.overlap.iter_mut().zip(signal) {
            *value += block;
        }
        // The overlap-add estimate is delayed by three hops. Compare it
        // with the matching input interval, never with a future syllable.
        let power = |x: &[f32]| x[..HOP].iter().map(|v| v * v).sum::<f32>();
        self.clean_energy = 0.75 * self.clean_energy + 0.25 * power(&self.overlap);
        self.mic_energy = 0.75 * self.mic_energy + 0.25 * power(&self.mic);
        Ok(())
    }

    pub(super) fn process(
        &mut self,
        mic: &[f32],
        render: &[f32],
        output: &mut [f32],
    ) -> Result<()> {
        for (near, far) in mic.chunks_exact(3).zip(render.chunks_exact(3)) {
            let index = WINDOW - HOP + self.offset;
            self.mic[index] = self.capture.sample(near, &self.filter);
            self.far[index] = self.playback.sample(far, &self.filter);
            self.offset += 1;
            if self.offset == HOP {
                self.estimate()?;
                self.mic.copy_within(HOP.., 0);
                self.far.copy_within(HOP.., 0);
                self.offset = 0;
            }
        }
        // Extra attenuation requires three independent indications of far-only
        // playback. Release immediately on near-end speech or absent playback.
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        let residual_echo = energy(render) > 1e-5
            && self.mic_energy > 1e-5
            && self.clean_energy < 0.01 * self.mic_energy
            && energy(output) < 0.01 * energy(mic);
        let target = if residual_echo { 0.5 } else { 1.0 };
        let step = (target - self.gain) / output.len().max(1) as f32;
        for value in output {
            self.gain += step;
            *value *= self.gain;
        }
        self.gain = target;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_stages_track_reference_energy_and_release_on_double_talk() {
        assert!(Stage::open(b"damaged", "incorrect").is_err());
        let mut guard = DoubleTalkGuard::new().unwrap();
        for frame in 0..40 {
            let render: [f32; 480] =
                std::array::from_fn(|i| (((480 * frame + i) * 29 % 127) as f32 - 63.0) / 512.0);
            let mic: [f32; 480] = std::array::from_fn(|i| {
                let voice = if frame < 20 {
                    0.0
                } else {
                    (((480 * frame + i) * 5 % 183) as f32 - 91.0) / 1024.0
                };
                render[i] * 0.5 + voice
            });
            let mut out = if frame < 20 {
                mic.map(|v| v * 0.05)
            } else {
                mic
            };
            guard.process(&mic, &render, &mut out).unwrap();
            if frame == 19 {
                assert_eq!(guard.gain, 0.5);
                assert!((out[100] - mic[100] * 0.025).abs() < 1e-7);
            }
            if frame > 20 {
                assert_eq!(
                    out, mic,
                    "near-end signal was attenuated during double talk"
                );
            }
        }
        // Independent NumPy + ONNX Runtime reference, 40 x 480 input
        // samples = 50 recurrent hops. State and overlap must span frames.
        assert_eq!(guard.offset, 0);
        assert!((guard.mic_energy - 0.3126735).abs() < 1e-4);
        assert!(
            (guard.clean_energy - 2.62877e-5).abs() < 2e-6,
            "{}",
            guard.clean_energy
        );
        let energy = |state: &[f32]| state.iter().map(|x| x * x).sum::<f32>();
        assert!((energy(&guard.spectral.state) - 20_993.9).abs() < 100.0);
        assert!((energy(&guard.temporal.state) - 12_484.26).abs() < 100.0);
        let next = DoubleTalkGuard::new().unwrap();
        assert_eq!(energy(&next.temporal.state), 0.0);
        assert_eq!(energy(&next.spectral.state), 0.0);
        assert_eq!(next.gain, 1.0);
    }
}
