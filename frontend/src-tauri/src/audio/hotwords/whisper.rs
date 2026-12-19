use std::{
    ffi::c_void,
    slice,
    sync::{Arc, Mutex},
};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperError, WhisperState, WhisperSysContext,
    WhisperSysState, WhisperTokenData,
};

use super::{
    snapshot,
    trie::{spelling_phrases, TokenBias, MAX_PHRASE_TOKENS},
};

struct WhisperBias {
    trie: TokenBias,
    prompt: Vec<i32>,
    vocabulary_size: usize,
    end_token: i32,
}

struct CachedBias {
    phrases: Arc<[String]>,
    bias: Arc<WhisperBias>,
}

/// The token graph is specific to the loaded model. Its immutable snapshot
/// can be shared by parallel decodes while a newer vocabulary is compiled.
pub(crate) struct Decoder {
    context: WhisperContext,
    cached: Mutex<Option<CachedBias>>,
}

impl Decoder {
    pub(crate) fn new(context: WhisperContext) -> Self {
        Self {
            context,
            cached: Mutex::new(None),
        }
    }

    fn compile(&self, phrases: Arc<[String]>) -> Arc<WhisperBias> {
        let mut cached = self.cached.lock().unwrap();
        if let Some(previous) = cached
            .as_ref()
            .filter(|previous| Arc::ptr_eq(&previous.phrases, &phrases))
        {
            return previous.bias.clone();
        }
        let end_token = self.context.token_eot();
        let pieces = (0..end_token).filter_map(|id| {
            self.context
                .token_to_cstr(id)
                .ok()
                .map(|piece| (id, piece.to_bytes()))
        });
        // Use whole phrases only and leave most of the decoder's context for
        // actual speech. The trie still covers every entry, including those
        // which do not fit in this short, model-specific initial context.
        let mut prompt = Vec::new();
        for phrase in phrases.iter() {
            let separator = if prompt.is_empty() { " " } else { ", " };
            let text = format!("{separator}{phrase}");
            if let Ok(tokens) = self.context.tokenize(&text, text.len()) {
                if prompt.len() + tokens.len() > 127 {
                    break;
                }
                if tokens.iter().all(|&id| (0..end_token).contains(&id)) {
                    prompt.extend(tokens);
                }
            }
        }
        if !prompt.is_empty() {
            if let Ok(tokens) = self.context.tokenize(".", 1) {
                prompt.extend(tokens);
            }
        }
        let bias = Arc::new(WhisperBias {
            prompt,
            trie: spelling_phrases(pieces, &phrases),
            vocabulary_size: self.context.n_vocab() as usize,
            end_token,
        });
        *cached = Some(CachedBias {
            phrases,
            bias: bias.clone(),
        });
        bias
    }

    /// Live and file transcriptions use the same hinted pass. A fallback
    /// must recover the caller's original temperature *and* beam width.
    pub(crate) fn transcribe_adaptive(
        &self,
        audio: &[f32],
        language: Option<&str>,
        configured_width: usize,
        temperature: f32,
    ) -> Result<WhisperState, WhisperError> {
        let (code, translate) = match language {
            None | Some("auto") => (None, false),
            Some("auto-translate") => (None, true),
            Some(code) => (Some(code), false),
        };
        let params = |hinted: bool| {
            let mut params = FullParams::new(SamplingStrategy::BeamSearch {
                beam_size: beam_size(configured_width, language, hinted),
                patience: 1.0,
            });
            params.set_language(code);
            params.set_translate(translate);
            // Disable timestamp-based segment skipping but retain per-token times.
            params.set_no_timestamps(true);
            params.set_token_timestamps(true);
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);
            params.set_suppress_blank(true);
            params.set_suppress_non_speech_tokens(true);
            // The live hardware profile's sampling temperature can alter
            // surrounding words even when the name itself is correct.
            params.set_temperature(if hinted { 0.3 } else { temperature });
            params.set_max_initial_ts(1.0);
            params.set_entropy_thold(2.4);
            params.set_logprob_thold(-1.0);
            params.set_no_speech_thold(0.55);
            params.set_max_len(200);
            params.set_single_segment(false);
            params
        };
        self.decode(params, audio, translate)
    }

    #[cfg(all(test, feature = "vocabulary-model-tests"))]
    pub(crate) fn transcribe(
        &self,
        params: FullParams<'_, '_>,
        audio: &[f32],
        translate: bool,
    ) -> Result<WhisperState, WhisperError> {
        self.decode(|_| params.clone(), audio, translate)
    }

    fn decode<'a, 'b>(
        &self,
        params: impl Fn(bool) -> FullParams<'a, 'b>,
        audio: &[f32],
        translate: bool,
    ) -> Result<WhisperState, WhisperError> {
        let mut state = self.context.create_state()?;
        let phrases = snapshot();
        let bias = (!translate && !phrases.is_empty() && audio.iter().any(|v| v.abs() > 0.001))
            .then(|| self.compile(phrases.clone()));
        if let Some(bias) = bias.as_ref().filter(|bias| !bias.trie.is_empty()) {
            let mut hinted = params(true);
            // whisper_full_with_state runs synchronously and joins its decoder
            // workers before returning. This immutable snapshot lives until then.
            unsafe {
                hinted.set_filter_logits_callback(Some(bias_logits));
                hinted.set_filter_logits_callback_user_data(Arc::as_ptr(bias).cast_mut().cast());
            }
            // Keep a single feature hop of left context for the first
            // analysis window. Never shift a chunk across a 30 s boundary.
            const HOP: usize = 160;
            if bias.prompt.is_empty() || audio.len() + HOP >= 30 * 16_000 {
                state.full(hinted, audio)?;
            } else {
                hinted.set_tokens(&bias.prompt);
                let mut padded = Vec::with_capacity(audio.len() + HOP);
                padded.resize(HOP, 0.);
                padded.extend_from_slice(audio);
                state.full(hinted, &padded)?;
            }
            let mut transcript = String::new();
            for i in 0..state.full_n_segments()? {
                transcript.push_str(&state.full_get_segment_text_lossy(i)?);
            }
            if contains_hint(&transcript, &phrases) {
                return Ok(state);
            }
            // Even trie-only hints can alter unrelated speech. If no complete
            // entry was decoded, use the original audio and parameters.
            drop(state);
            state = self.context.create_state()?;
        }
        state.full(params(false), audio)?;
        Ok(state)
    }
}

/// Width one discards the competing spelling before the rest of the
/// phrase is available. Leave unhinted and translated sessions unchanged.
pub(super) fn beam_size(configured: usize, language: Option<&str>, hinted: bool) -> i32 {
    if language != Some("auto-translate") && hinted {
        configured.max(2) as i32
    } else {
        configured as i32
    }
}

fn contains_hint(transcript: &str, phrases: &[String]) -> bool {
    let transcript = transcript.to_lowercase();
    phrases.iter().any(|phrase| {
        let phrase = phrase.to_lowercase();
        !phrase.is_empty()
            && transcript.match_indices(&phrase).any(|(start, _)| {
                let end = start + phrase.len();
                !transcript[..start].ends_with(char::is_alphanumeric)
                    && !transcript[end..].starts_with(char::is_alphanumeric)
            })
    })
}

unsafe extern "C" fn bias_logits(
    _ctx: *mut WhisperSysContext,
    _state: *mut WhisperSysState,
    tokens: *const WhisperTokenData,
    n_tokens: i32,
    logits: *mut f32,
    user_data: *mut c_void,
) {
    // whisper.cpp supplies a mutable vocabulary-sized logit buffer for this
    // decoder and its generated tokens. Empty histories may use a null pointer.
    let bias = unsafe { &*user_data.cast::<WhisperBias>() };
    let logits = unsafe { slice::from_raw_parts_mut(logits, bias.vocabulary_size) };
    let mut recent = [0; MAX_PHRASE_TOKENS];
    let count = (n_tokens.max(0) as usize).min(recent.len());
    if count > 0 {
        let start = n_tokens as usize - count;
        let tail = unsafe { slice::from_raw_parts(tokens.add(start), count) };
        for (position, token) in recent.iter_mut().zip(tail) {
            *position = token.id;
        }
    }
    bias.trie.apply(
        logits,
        &recent[..count],
        count == n_tokens.max(0) as usize,
        bias.end_token,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    #[cfg(feature = "vocabulary-model-tests")]
    #[test]
    fn full_window_without_a_name_retries_with_original_parameters() {
        use super::super::{PHRASES, SAVE};
        use std::{cell::RefCell, fs, path::PathBuf};
        use whisper_rs::WhisperContextParameters;

        let _guard = SAVE.lock().unwrap();
        let original = snapshot();
        let directory = PathBuf::from(std::env::var_os("MEET_HOTWORD_TEST_DIR").unwrap());
        let decoder = Decoder::new(
            WhisperContext::new_with_params(
                directory.join("ggml-tiny-q5_1.bin").to_str().unwrap(),
                WhisperContextParameters {
                    use_gpu: false,
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        let mut audio: Vec<f32> = fs::read(directory.join("control.f32"))
            .unwrap()
            .chunks_exact(4)
            .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
            .collect();
        // With one extra feature hop the input would start another window.
        audio.resize(30 * 16_000 - 160, 0.);
        let passes = RefCell::new(Vec::new());
        let decode = || {
            let state = decoder
                .decode(
                    |hinted| {
                        passes.borrow_mut().push(hinted);
                        let mut params = FullParams::new(SamplingStrategy::BeamSearch {
                            beam_size: if hinted { 2 } else { 1 },
                            patience: 1.,
                        });
                        params.set_language(Some("en"));
                        params.set_print_realtime(false);
                        params.set_print_progress(false);
                        params.set_no_timestamps(true);
                        params
                    },
                    &audio,
                    false,
                )
                .unwrap();
            (0..state.full_n_segments().unwrap())
                .map(|i| state.full_get_segment_text_lossy(i).unwrap())
                .collect::<String>()
        };
        *PHRASES.write().unwrap() = Arc::from([]);
        let baseline = decode();
        assert_eq!(passes.take(), [false]);
        assert!(!baseline.trim().is_empty());
        *PHRASES.write().unwrap() = Arc::from(["Luma Zentro".into(), "Novera Systems".into()]);
        let actual = decode();
        *PHRASES.write().unwrap() = original;
        assert_eq!(passes.take(), [true, false]);
        assert_eq!(
            actual, baseline,
            "unrelated speech changed at the window boundary"
        );
    }

    #[test]
    fn prompt_acceptance_requires_a_whole_phrase() {
        let phrases = ["Red Kite".into(), "Echo".into()];
        assert!(contains_hint("We use red kite.", &phrases));
        assert!(contains_hint("ECHO!", &phrases));
        assert!(!contains_hint("A red kitten echoes.", &phrases));
        assert!(!contains_hint("Forecho flickered kites.", &phrases));
    }

    #[test]
    fn whisper_callback_respects_the_logit_buffer_and_generated_prefix() {
        let mut trie = TokenBias::new();
        trie.insert(&[1, 2], true);
        let bias = WhisperBias {
            prompt: Vec::new(),
            trie,
            vocabulary_size: 4,
            end_token: 3,
        };
        let user_data = (&bias as *const WhisperBias).cast_mut().cast();
        let mut logits = [0.9, 0.4, 0.2, 0.1, 227.0];
        unsafe {
            bias_logits(
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
                0,
                logits.as_mut_ptr(),
                user_data,
            );
        }
        assert_eq!(logits[1], 1.4);
        assert_eq!(logits[2], 0.2);
        assert_eq!(logits[4], 227.0);
        let tokens = [WhisperTokenData {
            id: 1,
            tid: 0,
            p: 0.0,
            plog: 0.0,
            pt: 0.0,
            ptsum: 0.0,
            t0: 0,
            t1: 0,
            t_dtw: 0,
            vlen: 0.0,
        }];
        unsafe {
            bias_logits(
                ptr::null_mut(),
                ptr::null_mut(),
                tokens.as_ptr(),
                1,
                logits.as_mut_ptr(),
                user_data,
            );
        }
        assert_eq!(logits[2], 2.2);
        assert_eq!(logits[3..], [0.1, 227.0]);
    }
}
