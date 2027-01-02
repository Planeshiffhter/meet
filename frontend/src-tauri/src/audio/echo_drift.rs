//! Correct the AEC render reference only. The output mix always uses the original
//! system samples and microphone timeline, even if the two hardware clocks drift.
use super::echo_cancellation::FRAME_SAMPLES as FRAME;

const PERIOD: usize = 10 * FRAME;
const PROBE: usize = 3 * FRAME;
const MAX_DELAY: usize = 20 * FRAME;
const STEP: usize = 8;
const MAX_RATE: f64 = 0.000_5;

pub(super) struct RenderClock {
    system: Vec<f32>,
    capture: Vec<f32>,
    coarse: Vec<f32>,
    since_probe: usize,
    last_lag: Option<f64>,
    delay: f64,
    rate: f64,
    missed: u8,
}

impl RenderClock {
    pub(super) fn new() -> Self {
        Self {
            system: vec![0.0; PROBE + MAX_DELAY],
            capture: vec![0.0; PROBE],
            coarse: vec![0.0; (PROBE + MAX_DELAY) / STEP],
            since_probe: 0,
            last_lag: None,
            delay: 0.0,
            rate: 0.0,
            missed: 0,
        }
    }

    pub(super) fn correction_ppm(&self) -> i32 {
        (self.rate * 1_000_000.0).round() as i32
    }

    pub(super) fn align(&mut self, mic: &[f32], render: &[f32], out: &mut [f32; FRAME]) {
        for (history, frame) in [(&mut self.capture, mic), (&mut self.system, render)] {
            history.copy_within(FRAME.., 0);
            let start = history.len() - FRAME;
            history[start..].copy_from_slice(frame);
        }
        self.since_probe += FRAME;
        if self.since_probe >= PERIOD {
            self.since_probe = 0;
            self.update();
        }
        // Fractional-delay interpolation resamples only the private reference.
        // Keep the last delay during near-end speech and silence.
        let start = self.system.len() - FRAME;
        for (i, sample) in out.iter_mut().enumerate() {
            self.delay = (self.delay + self.rate).clamp(0.0, MAX_DELAY as f64);
            let index = start + i - self.delay as usize;
            *sample = self.system[index]
                + self.delay.fract() as f32 * (self.system[index - 1] - self.system[index]);
        }
    }

    fn update(&mut self) {
        let lag = self.estimate();
        let previous = self.last_lag;
        if let Some(lag) = lag {
            if let Some(old) = previous {
                let elapsed = PERIOD as f64 * (1.0 + self.missed as f64);
                let slope = (lag - old) / elapsed;
                if slope.abs() <= MAX_RATE {
                    // Leave up to 10 ms of positive acoustic delay for AEC3.
                    // Slew small changes across the next observation interval.
                    let target = (lag - FRAME as f64).max(0.0);
                    if (self.delay - target).abs() > elapsed * MAX_RATE + 1.0 {
                        self.delay = target;
                    }
                    let error = target - self.delay;
                    self.rate = if target == 0.0 {
                        0.0
                    } else {
                        (slope + error / PERIOD as f64).clamp(-MAX_RATE, MAX_RATE)
                    };
                    self.missed = 0;
                    self.last_lag = Some(lag);
                    return;
                }
            } else {
                self.last_lag = Some(lag);
                self.missed = 0;
                return;
            }
        }
        self.missed = self.missed.saturating_add(1);
        self.rate = 0.0;
        if self.missed >= 5 {
            self.last_lag = None;
        }
    }

    fn estimate(&mut self) -> Option<f64> {
        if power(&self.capture) < 1e-6 {
            return None;
        }
        // Once locked, only probe the neighborhood reachable at the drift
        // limit. A changed acoustic path can be reacquired after loss of lock.
        let rough = if let Some(lag) = self.last_lag {
            lag.round() as usize
        } else {
            let mut probe = [0.0; PROBE / STEP];
            for (sample, chunk) in probe.iter_mut().zip(self.capture.chunks_exact(STEP)) {
                *sample = chunk.iter().sum();
            }
            for (sample, chunk) in self.coarse.iter_mut().zip(self.system.chunks_exact(STEP)) {
                *sample = chunk.iter().sum();
            }
            peak(&probe, &self.coarse, 0, MAX_DELAY / STEP, 0.35)? * STEP
        };
        let span = if self.last_lag.is_some() {
            3 * (1 + self.missed as usize)
        } else {
            STEP
        };
        let start = rough.saturating_sub(span).max(1);
        let end = (rough + span).min(MAX_DELAY - 1);
        let lag = peak(&self.capture, &self.system, start, end, 0.65)?;
        // Fit adjacent sample weights to resolve fractional lag. Reject weak
        // matches above so speech unrelated to playback cannot steer the clock.
        let at = MAX_DELAY - lag;
        let reference = &self.system[at..at + PROBE];
        let left = &self.system[at - 1..at - 1 + PROBE];
        let right = &self.system[at + 1..at + 1 + PROBE];
        let (adjacent, sign) = if dot(&self.capture, left).abs() > dot(&self.capture, right).abs() {
            (left, 1.0)
        } else {
            (right, -1.0)
        };
        let xy = dot(reference, adjacent);
        let a = dot(&self.capture, reference);
        let b = dot(&self.capture, adjacent);
        let near = a * power(adjacent) - b * xy;
        let far = b * power(reference) - a * xy;
        let fraction = far / (near + far);
        if !fraction.is_finite() {
            return None;
        }
        Some(lag as f64 + sign * fraction.clamp(0.0, 0.5) as f64)
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn power(a: &[f32]) -> f32 {
    dot(a, a)
}
fn peak(
    probe: &[f32],
    reference: &[f32],
    start: usize,
    end: usize,
    threshold: f32,
) -> Option<usize> {
    let mut score = threshold * threshold * power(probe);
    let mut best = None;
    for delay in start..=end {
        let right = reference.len() - delay;
        let window = &reference[right - probe.len()..right];
        let correlation = dot(probe, window);
        let energy = power(window);
        if energy > 1e-6 && correlation * correlation > score * energy {
            score = correlation * correlation / energy;
            best = Some(delay);
        }
    }
    best
}
