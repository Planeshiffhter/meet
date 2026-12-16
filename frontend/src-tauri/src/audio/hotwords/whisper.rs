use std::{
    ffi::c_void,
    slice,
    sync::{Arc, Mutex},
};
use whisper_rs::{
    FullParams, WhisperContext, WhisperError, WhisperState, WhisperSysContext, WhisperSysState,
    WhisperTokenData,
};

use super::{
    snapshot,
    trie::{spelling_phrases, TokenBias, MAX_PHRASE_TOKENS},
};

struct WhisperBias {
    trie: TokenBias,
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
        let bias = Arc::new(WhisperBias {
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

    pub(crate) fn transcribe(
        &self,
        mut params: FullParams<'_, '_>,
        audio: &[f32],
        translate: bool,
    ) -> Result<WhisperState, WhisperError> {
        let mut state = self.context.create_state()?;
        let phrases = snapshot();
        let bias = (!translate && !phrases.is_empty()).then(|| self.compile(phrases));
        if let Some(bias) = bias.as_ref().filter(|bias| !bias.trie.is_empty()) {
            // whisper_full_with_state runs synchronously and joins its decoder
            // workers before returning. This immutable snapshot lives until then.
            unsafe {
                params.set_filter_logits_callback(Some(bias_logits));
                params.set_filter_logits_callback_user_data(Arc::as_ptr(bias).cast_mut().cast());
            }
        }
        state.full(params, audio)?;
        Ok(state)
    }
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

    #[test]
    fn whisper_callback_respects_the_logit_buffer_and_generated_prefix() {
        let mut trie = TokenBias::new();
        trie.insert(&[1, 2], true);
        let bias = WhisperBias {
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
