use ndarray::{Array, Array1, Array2, Array3, ArrayD, ArrayViewD, IxDyn};
use once_cell::sync::Lazy;
use ort::execution_providers::CPUExecutionProvider;
use ort::inputs;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::TensorRef;
use regex::Regex;

use std::fs;
use std::path::Path;

use crate::audio::hotwords::{parakeet_bias, retry_target, TokenBias};

pub type DecoderState = (Array3<f32>, Array3<f32>);

const SUBSAMPLING_FACTOR: usize = 8;
const WINDOW_SIZE: f32 = 0.01;
const MAX_TOKENS_PER_STEP: usize = 3;
const TDT_DURATIONS: [usize; 5] = [0, 1, 2, 3, 4];

static DECODE_SPACE_RE: Lazy<Result<Regex, regex::Error>> =
    Lazy::new(|| Regex::new(r"\A\s|\s\B|(\s)\b"));

#[derive(Debug, Clone)]
pub struct TimestampedResult {
    pub text: String,
    pub timestamps: Vec<f32>,
    pub tokens: Vec<String>,
}

#[derive(thiserror::Error, Debug)]
pub enum ParakeetError {
    #[error("ORT error")]
    Ort(#[from] ort::Error),
    #[error("I/O error")]
    Io(#[from] std::io::Error),
    #[error("ndarray shape error")]
    Shape(#[from] ndarray::ShapeError),
    #[error("Model input not found: {0}")]
    InputNotFound(String),
    #[error("Model output not found: {0}")]
    OutputNotFound(String),
    #[error("Failed to get tensor shape for input: {0}")]
    TensorShape(String),
    #[error("Invalid Parakeet inference output in {0}")]
    InvalidInference(&'static str),
    #[error("ONNX Runtime unavailable: {0}")]
    RuntimeUnavailable(String),
}

pub struct ParakeetModel {
    encoder: Session,
    decoder_joint: Session,
    preprocessor: Session,
    vocab: Vec<String>,
    blank_idx: i32,
    vocab_size: usize,
}

impl Drop for ParakeetModel {
    fn drop(&mut self) {
        log::debug!("Dropping ParakeetModel with {} vocab tokens", self.vocab.len());
    }
}

impl ParakeetModel {
    pub fn new<P: AsRef<Path>>(model_dir: P, quantized: bool) -> Result<Self, ParakeetError> {
        let encoder = Self::init_session(&model_dir, "encoder-model", None, quantized)?;
        let decoder_joint = Self::init_session(&model_dir, "decoder_joint-model", None, quantized)?;
        let preprocessor = Self::init_session(&model_dir, "nemo128", None, false)?;

        let (vocab, blank_idx) = Self::load_vocab(&model_dir)?;
        let vocab_size = vocab.len();

        log::info!(
            "Loaded Parakeet vocabulary with {} tokens, blank_idx={}",
            vocab_size,
            blank_idx
        );

        Ok(Self {
            encoder,
            decoder_joint,
            preprocessor,
            vocab,
            blank_idx,
            vocab_size,
        })
    }

    fn init_session<P: AsRef<Path>>(
        model_dir: P,
        model_name: &str,
        intra_threads: Option<usize>,
        try_quantized: bool,
    ) -> Result<Session, ParakeetError> {
        crate::ensure_onnx_runtime_available()
            .map_err(|error| ParakeetError::RuntimeUnavailable(error.to_string()))?;

        let providers = vec![CPUExecutionProvider::default().build()];

        // Try quantized version first if requested, fallback to regular version
        let model_filename = if try_quantized {
            let quantized_name = format!("{}.int8.onnx", model_name);
            let quantized_path = model_dir.as_ref().join(&quantized_name);
            if quantized_path.exists() {
                log::info!("Loading quantized Parakeet model from {}...", quantized_name);
                quantized_name
            } else {
                let regular_name = format!("{}.onnx", model_name);
                log::info!(
                    "Quantized model not found, loading regular Parakeet model from {}...",
                    regular_name
                );
                regular_name
            }
        } else {
            let regular_name = format!("{}.onnx", model_name);
            log::info!("Loading Parakeet model from {}...", regular_name);
            regular_name
        };

        // Avoid saturating U8S8 intermediate sums on AVX2. Keep graph execution
        // sequential. Three independent sessions otherwise each create their
        // own inter-op pool, including on CPU-constrained desktop machines.
        let threads = intra_threads
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(2)));
        let mut builder = Session::builder()?
            .with_config_entry("session.x64quantprecision", "1")?
            .with_optimization_level(GraphOptimizationLevel::Level3)?
            .with_execution_providers(providers)?
            .with_parallel_execution(false)?
            .with_intra_threads(threads)?;

        let session = builder.commit_from_file(model_dir.as_ref().join(&model_filename))?;

        for input in &session.inputs {
            log::info!(
                "Parakeet Model '{}' input: name={}, type={:?}",
                model_filename,
                input.name,
                input.input_type
            );
        }

        Ok(session)
    }

    fn load_vocab<P: AsRef<Path>>(model_dir: P) -> Result<(Vec<String>, i32), ParakeetError> {
        let vocab_path = model_dir.as_ref().join("vocab.txt");
        let content = fs::read_to_string(vocab_path)?;

        let mut max_id = 0;
        let mut tokens_with_ids: Vec<(String, usize)> = Vec::new();
        let mut blank_idx: Option<usize> = None;

        for line in content.lines() {
            let parts: Vec<&str> = line.trim_end().split(' ').collect();
            if parts.len() >= 2 {
                let token = parts[0].to_string();
                if let Ok(id) = parts[1].parse::<usize>() {
                    if token == "<blk>" {
                        blank_idx = Some(id);
                    }
                    tokens_with_ids.push((token, id));
                    max_id = max_id.max(id);
                }
            }
        }

        // Create vocab vector with \u2581 replaced with space
        let mut vocab = vec![String::new(); max_id + 1];
        for (token, id) in tokens_with_ids {
            vocab[id] = token.replace('\u{2581}', " ");
        }

        let blank_idx = blank_idx.ok_or_else(|| {
            ParakeetError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Missing <blk> token in vocabulary",
            ))
        })? as i32;

        Ok((vocab, blank_idx))
    }

    pub fn preprocess(
        &mut self,
        waveforms: &ArrayViewD<f32>,
        waveforms_lens: &ArrayViewD<i64>,
    ) -> Result<(ArrayD<f32>, ArrayD<i64>), ParakeetError> {
        let inputs = inputs![
            "waveforms" => TensorRef::from_array_view(waveforms.view())?,
            "waveforms_lens" => TensorRef::from_array_view(waveforms_lens.view())?,
        ];
        let outputs = self.preprocessor.run(inputs)?;

        let features = outputs
            .get("features")
            .ok_or_else(|| ParakeetError::OutputNotFound("features".to_string()))?
            .try_extract_array()?;
        let features_lens = outputs
            .get("features_lens")
            .ok_or_else(|| ParakeetError::OutputNotFound("features_lens".to_string()))?
            .try_extract_array()?;

        Ok((features.to_owned(), features_lens.to_owned()))
    }

    pub fn encode(
        &mut self,
        audio_signal: &ArrayViewD<f32>,
        length: &ArrayViewD<i64>,
    ) -> Result<(ArrayD<f32>, ArrayD<i64>), ParakeetError> {
        let inputs = inputs![
            "audio_signal" => TensorRef::from_array_view(audio_signal.view())?,
            "length" => TensorRef::from_array_view(length.view())?,
        ];
        let outputs = self.encoder.run(inputs)?;

        let encoder_output = outputs
            .get("outputs")
            .ok_or_else(|| ParakeetError::OutputNotFound("outputs".to_string()))?
            .try_extract_array()?;
        let encoded_lengths = outputs
            .get("encoded_lengths")
            .ok_or_else(|| ParakeetError::OutputNotFound("encoded_lengths".to_string()))?
            .try_extract_array()?;

        let encoder_output = encoder_output.permuted_axes(IxDyn(&[0, 2, 1]));

        Ok((encoder_output.to_owned(), encoded_lengths.to_owned()))
    }

    pub fn create_decoder_state(&self) -> Result<DecoderState, ParakeetError> {
        // Get input shapes from decoder model
        let inputs = &self.decoder_joint.inputs;

        let state1_shape = inputs
            .iter()
            .find(|input| input.name == "input_states_1")
            .ok_or_else(|| ParakeetError::InputNotFound("input_states_1".to_string()))?
            .input_type
            .tensor_shape()
            .ok_or_else(|| ParakeetError::TensorShape("input_states_1".to_string()))?;

        let state2_shape = inputs
            .iter()
            .find(|input| input.name == "input_states_2")
            .ok_or_else(|| ParakeetError::InputNotFound("input_states_2".to_string()))?
            .input_type
            .tensor_shape()
            .ok_or_else(|| ParakeetError::TensorShape("input_states_2".to_string()))?;

        // Create zero states with batch_size=1
        // Shape is [2, -1, 640] so we use [2, 1, 640] for batch_size=1
        let state1 = Array::zeros((
            state1_shape[0] as usize,
            1, // batch_size = 1
            state1_shape[2] as usize,
        ));

        let state2 = Array::zeros((
            state2_shape[0] as usize,
            1, // batch_size = 1
            state2_shape[2] as usize,
        ));

        Ok((state1, state2))
    }

    pub fn decode_step(
        &mut self,
        prev_tokens: &[i32],
        prev_state: &DecoderState,
        encoder_out: &ArrayViewD<f32>, // [time_steps, 1024]
    ) -> Result<(ArrayD<f32>, DecoderState), ParakeetError> {

        // Get last token or blank_idx if empty
        let target_token = prev_tokens.last().copied().unwrap_or(self.blank_idx);

        // Prepare inputs matching Python: encoder_out[None, :, None] -> [1, time_steps, 1]
        let encoder_outputs = encoder_out
            .to_owned()
            .insert_axis(ndarray::Axis(0))
            .insert_axis(ndarray::Axis(2));
        let targets = Array2::from_shape_vec((1, 1), vec![target_token])?;
        let target_length = Array1::from_vec(vec![1]);

        let inputs = inputs![
            "encoder_outputs" => TensorRef::from_array_view(encoder_outputs.view())?,
            "targets" => TensorRef::from_array_view(targets.view())?,
            "target_length" => TensorRef::from_array_view(target_length.view())?,
            "input_states_1" => TensorRef::from_array_view(prev_state.0.view())?,
            "input_states_2" => TensorRef::from_array_view(prev_state.1.view())?,
        ];

        let outputs = self.decoder_joint.run(inputs)?;

        let logits = outputs
            .get("outputs")
            .ok_or_else(|| ParakeetError::OutputNotFound("outputs".to_string()))?
            .try_extract_array()?;
        let state1 = outputs
            .get("output_states_1")
            .ok_or_else(|| ParakeetError::OutputNotFound("output_states_1".to_string()))?
            .try_extract_array()?;
        let state2 = outputs
            .get("output_states_2")
            .ok_or_else(|| ParakeetError::OutputNotFound("output_states_2".to_string()))?
            .try_extract_array()?;

        // Squeeze outputs like Python (remove batch dimension)
        let logits = logits.remove_axis(ndarray::Axis(0));

        // Convert ArrayD back to Array3 to match expected return type
        let state1_3d = state1.to_owned().into_dimensionality::<ndarray::Ix3>()?;
        let state2_3d = state2.to_owned().into_dimensionality::<ndarray::Ix3>()?;

        Ok((logits.to_owned(), (state1_3d, state2_3d)))
    }

    pub fn recognize_batch(
        &mut self,
        waveforms: &ArrayViewD<f32>,
        waveforms_len: &ArrayViewD<i64>,
    ) -> Result<Vec<TimestampedResult>, ParakeetError> {
        let vocabulary = parakeet_bias(&self.vocab, self.blank_idx);
        self.recognize_with_bias(
            waveforms,
            waveforms_len,
            vocabulary.as_ref().map(|(trie, _)| trie),
        )
    }

    fn recognize_with_bias(
        &mut self,
        waveforms: &ArrayViewD<f32>,
        waveforms_len: &ArrayViewD<i64>,
        vocabulary: Option<&TokenBias>,
    ) -> Result<Vec<TimestampedResult>, ParakeetError> {
        // Reject corrupt input rather than returning a plausible empty transcript.
        if waveforms.iter().any(|s| !s.is_finite()) {
            return Err(ParakeetError::InvalidInference("waveform"));
        }
        // Preprocess and encode
        let (features, features_lens) = self.preprocess(waveforms, waveforms_len)?;
        if features.iter().any(|v| !v.is_finite()) {
            return Err(ParakeetError::InvalidInference("preprocessor features"));
        }
        let (encoder_out, encoder_out_lens) =
            self.encode(&features.view(), &features_lens.view())?;
        if encoder_out.ndim() != 3
            || encoder_out.shape()[0] != waveforms_len.len()
            || encoder_out_lens.len() != waveforms_len.len()
            || encoder_out.iter().any(|v| !v.is_finite())
        {
            return Err(ParakeetError::InvalidInference("encoder"));
        }
        // Decode for each batch item
        let mut results = Vec::new();
        for (encodings, &encodings_len) in encoder_out.outer_iter().zip(encoder_out_lens.iter()) {
            let frames = checked_frames(encodings_len, encodings.shape()[0])?;
            let (tokens, timestamps) =
                self.decode_sequence(&encodings.view(), frames, vocabulary)?;
            let result = self.decode_tokens(tokens, timestamps);
            results.push(result);
        }

        Ok(results)
    }

    fn decode_sequence(
        &mut self,
        encodings: &ArrayViewD<f32>, // [time_steps, 1024]
        encodings_len: usize,
        vocabulary: Option<&TokenBias>,
    ) -> Result<(Vec<i32>, Vec<usize>), ParakeetError> {
        let mut prev_state = self.create_decoder_state()?;
        let mut tokens = Vec::new();
        let mut timestamps = Vec::new();

        let mut t = 0;
        let mut emitted_tokens = 0;

        while t < encodings_len {
            let encoder_step = encodings.slice(ndarray::s![t, ..]);
            // Convert to dynamic dimension to match decode_step parameter type
            let encoder_step_dyn = encoder_step.to_owned().into_dyn();
            let (mut probs, new_state) =
                self.decode_step(&tokens, &prev_state, &encoder_step_dyn.view())?;

            // For TDT models, split output into vocab logits and duration logits
            // output[:vocab_size] = vocabulary logits
            // output[vocab_size:] = duration logits
            let is_tdt = probs.len() > self.vocab_size;
            let vocab_logits_slice = probs.as_slice_mut().ok_or_else(|| {
                ParakeetError::Shape(ndarray::ShapeError::from_kind(
                    ndarray::ErrorKind::IncompatibleShape,
                ))
            })?;

            validate_logits(vocab_logits_slice, self.vocab_size)?;
            let (vocab_logits, duration_logits) = if is_tdt {
                let (v, d) = vocab_logits_slice.split_at_mut(self.vocab_size);
                (v, Some(d))
            } else {
                (vocab_logits_slice, None)
            };
            if let Some(vocabulary) = vocabulary {
                vocabulary.apply(vocab_logits, &tokens, true, self.blank_idx);
            }

            // Get argmax token from vocabulary logits only
            let token = vocab_logits
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(idx, _)| idx as i32)
                .unwrap_or(self.blank_idx);

            if token != self.blank_idx {
                prev_state = new_state;
                tokens.push(token);
                timestamps.push(t);
                emitted_tokens += 1;
            }

            if let Some(duration_logits) = duration_logits {
                // TDT: advance by the model's predicted duration (frames to skip).
                let dur_idx = duration_logits
                    .iter()
                    .enumerate()
                    .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                    .map(|(idx, _)| idx)
                    .unwrap_or(0);
                let mut skip = TDT_DURATIONS.get(dur_idx).copied().unwrap_or(1);

                // Ensure forward progress on blank-with-zero-duration, and cap
                // same-frame emissions to avoid runaway repetition.
                if skip == 0 && (token == self.blank_idx || emitted_tokens >= MAX_TOKENS_PER_STEP) {
                    skip = 1;
                }
                if skip > 0 {
                    t += skip;
                    emitted_tokens = 0;
                }
            } else {
                // RNN-T greedy: advance one frame on blank or after emission cap.
                if token == self.blank_idx || emitted_tokens >= MAX_TOKENS_PER_STEP {
                    t += 1;
                    emitted_tokens = 0;
                }
            }
        }


        Ok((tokens, timestamps))
    }

    fn decode_tokens(&self, ids: Vec<i32>, timestamps: Vec<usize>) -> TimestampedResult {
        let tokens: Vec<String> = ids
            .iter()
            .filter_map(|&id| {
                let idx = id as usize;
                if idx < self.vocab.len() {
                    Some(self.vocab[idx].clone())
                } else {
                    None
                }
            })
            .collect();

        let text = match &*DECODE_SPACE_RE {
            Ok(regex) => regex
                .replace_all(&tokens.join(""), |caps: &regex::Captures| {
                    if caps.get(1).is_some() {
                        " "
                    } else {
                        ""
                    }
                })
                .to_string(),
            Err(_) => tokens.join(""), // Fallback if regex failed to compile
        };

        let float_timestamps: Vec<f32> = timestamps
            .iter()
            .map(|&t| WINDOW_SIZE * SUBSAMPLING_FACTOR as f32 * t as f32)
            .collect();

        TimestampedResult {
            text,
            timestamps: float_timestamps,
            tokens,
        }
    }

    pub fn transcribe_samples(
        &mut self,
        samples: Vec<f32>,
    ) -> Result<TimestampedResult, ParakeetError> {
        let vocabulary = parakeet_bias(&self.vocab, self.blank_idx);
        let bias = vocabulary.as_ref().map(|(trie, _)| trie);
        let first = self.decode_samples(&samples, bias)?;
        let Some((_, phrases)) = &vocabulary else {
            return Ok(first);
        };
        retry_verified_name(&samples, first, phrases, |shifted| {
            self.decode_samples(shifted, bias)
        })
    }

    fn decode_samples(
        &mut self,
        samples: &[f32],
        bias: Option<&TokenBias>,
    ) -> Result<TimestampedResult, ParakeetError> {
        let batch_size = 1;
        let samples_len = samples.len();

        // Create waveforms array [batch_size, samples_len]
        let waveforms =
            ndarray::ArrayView2::from_shape((batch_size, samples_len), samples)?.into_dyn();

        // Create waveforms_lens array [batch_size] with the actual length
        let waveforms_lens = Array1::from_vec(vec![samples_len as i64]).into_dyn();

        // Run recognition to get detailed results
        let results = self.recognize_with_bias(&waveforms, &waveforms_lens.view(), bias)?;

        // Extract the first (and only) result
        let timestamped_result = results.into_iter().next().ok_or_else(|| {
            ParakeetError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "No transcription result returned",
            ))
        })?;

        Ok(timestamped_result)
    }
}

/// Shift a short, unambiguous near miss by a quarter of an 80 ms encoder
/// step. A second alignment is only justified if the first retry independently
/// suggests the same complete sentence. Never manufacture output tokens.
fn retry_verified_name(
    samples: &[f32],
    first: TimestampedResult,
    phrases: &[String],
    mut decode: impl FnMut(&[f32]) -> Result<TimestampedResult, ParakeetError>,
) -> Result<TimestampedResult, ParakeetError> {
    const RATE: usize = 16_000;
    const QUARTER: usize = (RATE as f32 * WINDOW_SIZE) as usize * SUBSAMPLING_FACTOR / 4;
    if samples.len() > RATE * 30 {
        return Ok(first);
    }
    let Some(expected) = retry_target(&first.text, phrases) else {
        return Ok(first);
    };
    let mut shifted = Vec::with_capacity(samples.len() + 2 * QUARTER);
    for offset in [QUARTER, 2 * QUARTER] {
        shifted.clear();
        shifted.resize(offset, 0.);
        shifted.extend_from_slice(samples);
        let mut result = decode(&shifted)?;
        #[cfg(all(test, feature = "vocabulary-model-tests"))]
        eprintln!(
            "Synthetic retry at {offset} samples: {:?} -> {:?}",
            first.text, result.text
        );
        if result.text == expected {
            for time in &mut result.timestamps {
                *time = (*time - offset as f32 / RATE as f32)
                    .clamp(0., samples.len() as f32 / RATE as f32);
            }
            return Ok(result);
        }
        if offset == QUARTER && retry_target(&result.text, phrases).as_ref() != Some(&expected) {
            break;
        }
    }
    Ok(first)
}

fn checked_frames(count: i64, available: usize) -> Result<usize, ParakeetError> {
    usize::try_from(count)
        .ok()
        .filter(|&n| n <= available)
        .ok_or(ParakeetError::InvalidInference("encoded length"))
}

fn validate_logits(logits: &[f32], vocab_size: usize) -> Result<(), ParakeetError> {
    if (logits.len() != vocab_size && logits.len() != vocab_size + TDT_DURATIONS.len())
        || logits.iter().any(|v| v.is_nan() || *v == f32::INFINITY)
        || !logits[..vocab_size].iter().any(|v| v.is_finite())
        || (logits.len() > vocab_size && !logits[vocab_size..].iter().any(|v| v.is_finite()))
    {
        return Err(ParakeetError::InvalidInference("decoder logits"));
    }
    Ok(())
}

#[cfg(test)]
mod inference_tests {
    use super::*;

    fn transcript(text: &str) -> TimestampedResult {
        TimestampedResult {
            text: text.into(),
            timestamps: vec![0., 0.12, 1.02],
            tokens: vec!["start".into(), "name".into(), "end".into()],
        }
    }

    #[test]
    fn second_alignment_requires_the_same_target_and_preserves_decoder_timing() {
        let phrases = ["Luma Zentro".to_string()];
        let audio = vec![0.25; 16_000];
        let mut offsets = Vec::new();
        let result = retry_verified_name(
            &audio,
            transcript("We use Luma and Troy in the office."),
            &phrases,
            |shifted| {
                let offset = shifted.len() - audio.len();
                offsets.push(offset);
                assert!(shifted[..offset].iter().all(|&v| v == 0.));
                assert_eq!(&shifted[offset..], audio.as_slice());
                let mut found = transcript(if offset == 320 {
                    "We use Luma Ventro in the office."
                } else {
                    "We use Luma Zentro in the office."
                });
                found.tokens[1] = format!("decoded at {offset}");
                Ok(found)
            },
        )
        .unwrap();
        assert_eq!(offsets, [320, 640]);
        assert_eq!(result.text, "We use Luma Zentro in the office.");
        assert_eq!(result.tokens[1], "decoded at 640");
        assert_eq!(result.timestamps[0], 0.);
        assert!((result.timestamps[1] - 0.08).abs() < 0.0001);
        assert!((result.timestamps[2] - 0.98).abs() < 0.0001);
    }

    #[test]
    fn name_retries_stop_on_changed_context_or_exhausted_bound_and_propagate_errors() {
        let phrases = ["Cedar Westfield".to_string()];
        let first = transcript("With Cedar Westfiel today");
        for (retry, count) in [
            ("With Cedar Westfield tomorrow", 1),
            ("With Cedar Westfiel tomorrow", 1),
            ("With Cedar Westfild today", 2),
        ] {
            let mut calls = 0;
            let result = retry_verified_name(&[0.2; 1200], first.clone(), &phrases, |_| {
                calls += 1;
                Ok(transcript(retry))
            })
            .unwrap();
            assert_eq!(calls, count);
            assert_eq!(result.text, first.text);
            assert_eq!(result.timestamps, first.timestamps);
        }
        let mut calls = 0;
        let confirmed = retry_verified_name(&[0.2; 1200], first.clone(), &phrases, |_| {
            calls += 1;
            Ok(transcript("With Cedar Westfield today"))
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(confirmed.text, "With Cedar Westfield today");
        assert_eq!(confirmed.timestamps[2], 1200. / 16_000.);
        let long = retry_verified_name(&vec![0.1; 480_001], first.clone(), &phrases, |_| {
            panic!("unexpected retry on long audio")
        })
        .unwrap();
        assert_eq!(long.text, first.text);
        let failure = retry_verified_name(&[0.2; 1200], first, &phrases, |_| {
            Err(ParakeetError::InvalidInference("retry"))
        });
        assert!(matches!(
            failure,
            Err(ParakeetError::InvalidInference("retry"))
        ));
    }

    #[test]
    fn rejects_impossible_lengths_and_nonfinite_decoder_outputs_before_argmax() {
        assert_eq!(checked_frames(3, 3).unwrap(), 3);
        assert!(checked_frames(-1, 3).is_err());
        assert!(checked_frames(4, 3).is_err());
        assert!(validate_logits(&[0., f32::NEG_INFINITY, 1.], 3).is_ok());
        assert!(validate_logits(&[1., 2., 3., 4., 5., 6., 7., 8.], 3).is_ok());
        for bad in [
            vec![0., 1.],
            vec![0.; 4],
            vec![0., f32::NAN, 1.],
            vec![f32::NEG_INFINITY; 3],
            vec![1., 2., 3., 0., 0., 0., 0., f32::INFINITY],
        ] {
            assert!(validate_logits(&bad, 3).is_err());
        }
    }
}
