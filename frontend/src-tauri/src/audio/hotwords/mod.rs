mod trie;
pub(crate) mod whisper;

use once_cell::sync::Lazy;
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};
use tauri::{AppHandle, Manager, Runtime};

pub(crate) use trie::TokenBias;

const FILE: &str = "transcription-vocabulary.json";
const MAX_FILE_BYTES: u64 = 32_768;
const MAX_PHRASES: usize = 64;
const MAX_PHRASE_CHARS: usize = 80;
static PHRASES: Lazy<RwLock<Arc<[String]>>> = Lazy::new(|| RwLock::new(Arc::from([])));
static SAVE: Mutex<()> = Mutex::new(());

fn path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join(FILE))
        .map_err(|_| "Could not locate local transcription vocabulary.".into())
}

pub(crate) fn load_on_startup<R: Runtime>(app: &AppHandle<R>) {
    match path(app).and_then(|path| read(&path)) {
        Ok(phrases) => *PHRASES.write().unwrap() = phrases.into(),
        Err(_) => log::warn!("Could not read the saved transcription vocabulary."),
    }
}

fn read(path: &Path) -> Result<Vec<String>, String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("Could not read the local transcription vocabulary.".into()),
    };
    let mut data = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Could not read the local transcription vocabulary.")?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err("The stored transcription vocabulary is too large.".into());
    }
    normalize(serde_json::from_slice(&data).map_err(|_| "Invalid transcription vocabulary file.")?)
}

fn save(path: &Path, phrases: &[String]) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid vocabulary file path"))?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(temp.as_file_mut(), phrases)?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

fn normalize(phrases: Vec<String>) -> Result<Vec<String>, String> {
    if phrases.len() > MAX_PHRASES {
        return Err(format!("Enter up to {MAX_PHRASES} phrases."));
    }
    let mut seen = HashSet::new();
    let mut canonical = Vec::with_capacity(phrases.len());
    for phrase in phrases {
        if phrase.chars().any(|c| c.is_control() && c != '\t') {
            return Err("Enter each vocabulary phrase on a separate line.".into());
        }
        let phrase = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
        if phrase.chars().count() > MAX_PHRASE_CHARS {
            return Err(format!(
                "Use {MAX_PHRASE_CHARS} characters or fewer per phrase."
            ));
        }
        if !phrase.is_empty() && seen.insert(phrase.to_lowercase()) {
            canonical.push(phrase);
        }
    }
    Ok(canonical)
}

pub(super) fn snapshot() -> Arc<[String]> {
    PHRASES.read().unwrap().clone()
}

pub(crate) fn parakeet_bias(vocab: &[String], blank: i32) -> Option<(TokenBias, Arc<[String]>)> {
    let phrases = snapshot();
    if phrases.is_empty() {
        return None;
    }
    let pieces = vocab.iter().enumerate().filter_map(|(id, piece)| {
        (id as i32 != blank && !piece.trim_start().starts_with('<'))
            .then_some((id as i32, piece.as_bytes()))
    });
    let trie = trie::spelling_phrases(pieces, &phrases);
    (!trie.is_empty()).then_some((trie, phrases))
}

/// A near miss may justify one more acoustic decode. Never replace the
/// transcript with this comparison key. Require the same surrounding words,
/// a full first word and one unambiguous multi-word phrase.
pub(crate) fn retry_target(text: &str, phrases: &[String]) -> Option<String> {
    let words: Vec<_> = text.split_whitespace().collect();
    let mut target = None;
    for phrase in phrases {
        let hint: Vec<_> = phrase.split_whitespace().collect();
        if hint.len() < 2 || hint[0].chars().count() < 3 {
            continue;
        }
        for (i, window) in words.windows(hint.len()).enumerate() {
            if window[0] != hint[0] || window == hint {
                continue;
            }
            let observed = window.join(" ");
            if observed.len() > 4 * MAX_PHRASE_CHARS {
                continue;
            }
            let edits = strsim::levenshtein(&observed, phrase);
            let end = i + hint.len();
            let replaced_end = if edits <= 2 && edits * 5 <= phrase.chars().count() {
                end
            } else if hint.len() == 2
                && words
                    .get(end)
                    .is_some_and(|extra| split_word_match(window[1], extra, hint[1]))
            {
                end + 1
            } else {
                continue;
            };
            if target.is_some() {
                return None;
            }
            let mut expected = words.clone();
            expected.splice(i..replaced_end, hint.iter().copied());
            target = Some(expected.join(" "));
        }
    }
    target
}

/// A single out-of-vocabulary word can be decoded as two common words.
/// Limit this retry to alphabetic fragments with at least half the target
/// in a contiguous run. The second acoustic pass must still agree exactly
/// with the whole utterance, including both sides of the split.
fn split_word_match(left: &str, right: &str, target: &str) -> bool {
    if left.len() + right.len() > 4 * MAX_PHRASE_CHARS
        || ![left, right, target]
            .iter()
            .all(|part| part.chars().all(char::is_alphabetic))
    {
        return false;
    }
    let target = target.to_lowercase();
    let observed = format!("{left}{right}").to_lowercase();
    let chars: Vec<_> = target.chars().collect();
    if chars.len() < 6 || strsim::levenshtein(&observed, &target) > 4 {
        return false;
    }
    let observed: Vec<_> = observed.chars().collect();
    let span = chars.len().div_ceil(2);
    chars
        .windows(span)
        .any(|part| observed.windows(span).any(|chunk| chunk == part))
}

#[tauri::command]
pub(crate) fn get_transcription_vocabulary() -> Vec<String> {
    snapshot().to_vec()
}

#[tauri::command]
pub(crate) async fn set_transcription_vocabulary<R: Runtime>(
    app: AppHandle<R>,
    phrases: Vec<String>,
) -> Result<Vec<String>, String> {
    let path = path(&app)?;
    let phrases = normalize(phrases)?;
    tokio::task::spawn_blocking(move || {
        let _guard = SAVE.lock().unwrap();
        save(&path, &phrases).map_err(|_| "Could not save the local transcription vocabulary.")?;
        *PHRASES.write().unwrap() = Arc::from(phrases.clone());
        Ok(phrases)
    })
    .await
    .map_err(|_| "Could not save the local transcription vocabulary.")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_requires_an_unambiguous_near_match_with_an_exact_first_word() {
        let hints = ["Ember Creek".to_string()];
        assert_eq!(
            retry_target("Visit Ember Crete today.", &hints).as_deref(),
            Some("Visit Ember Creek today.")
        );
        for text in [
            "Visit Amber Crete today.",
            "Ember Creek",
            "Ember Field",
            "Ember Crete Ember Crete",
        ] {
            assert_eq!(retry_target(text, &hints), None);
        }
        assert_eq!(
            retry_target("Ember Crete", &["Ember Creek".into(), "Ember Crewe".into()]),
            None
        );
        assert_eq!(retry_target("Amber", &["Ember".into()]), None);
    }

    #[test]
    fn split_names_require_a_unique_anchor_and_matching_surrounding_transcript() {
        let hints = ["Luma Zentro".to_string()];
        assert_eq!(
            retry_target("We use Luma and Troy in the office.", &hints).as_deref(),
            Some("We use Luma Zentro in the office.")
        );
        assert_eq!(
            retry_target("With Cedar west field today", &["Cedar Westfield".into()]).as_deref(),
            Some("With Cedar Westfield today")
        );
        for text in [
            "We use Lima and Troy in the office.",
            "We use Luma and Mary in the office.",
            "We use Luma and. Troy in the office.",
            "We use Luma Zentro in the office.",
            "Luma and Troy or Luma and Troy",
        ] {
            assert_eq!(retry_target(text, &hints), None);
        }
        assert_eq!(
            retry_target(
                "Luma and Troy",
                &["Luma Zentro".into(), "Luma Antroy".into()]
            ),
            None
        );
    }

    #[test]
    fn normalizes_vocabulary_saves_replacements_and_rejects_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        assert!(read(&file).unwrap().is_empty());
        let words = normalize(vec![
            "  Flux   Core  ".into(),
            "flux core".into(),
            "".into(),
            "बैठक".into(),
        ])
        .unwrap();
        assert_eq!(words, ["Flux Core", "बैठक"]);
        save(&file, &words).unwrap();
        assert_eq!(read(&file).unwrap(), words);
        assert!(normalize(vec!["bad\nterm".into()]).is_err());
        assert!(normalize(vec!["x".repeat(MAX_PHRASE_CHARS + 1)]).is_err());
        assert!(normalize(vec!["x".into(); MAX_PHRASES + 1]).is_err());
        save(&file, &[]).unwrap();
        assert!(read(&file).unwrap().is_empty());
    }

    #[cfg(feature = "vocabulary-model-tests")]
    #[test]
    fn local_decoders_accept_vocabulary_changes_and_return_to_the_original_result() {
        use crate::parakeet_engine::ParakeetModel;
        use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

        let _guard = SAVE.lock().unwrap();
        let original = snapshot();
        let directory = PathBuf::from(std::env::var_os("MEET_HOTWORD_TEST_DIR").unwrap());
        let whisper = whisper::Decoder::new(
            WhisperContext::new_with_params(
                directory.join("whisper-en-q5_1.bin").to_str().unwrap(),
                WhisperContextParameters {
                    use_gpu: false,
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        // Exercise the product's actual adaptive parameters as well as the
        // fixed greedy and beam configurations. The English-only Tiny model
        // is mounted under the tiny-q5_1 catalog filename in this test profile.
        let models = tempfile::tempdir().unwrap();
        fs::copy(
            directory.join("whisper-en-q5_1.bin"),
            models.path().join("ggml-tiny-q5_1.bin"),
        )
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let engine = crate::whisper_engine::WhisperEngine::new_with_models_dir(Some(
            models.path().to_path_buf(),
        ))
        .unwrap();
        runtime.block_on(async {
            engine.discover_models().await.unwrap();
            engine.load_model("tiny-q5_1").await.unwrap();
        });
        let mut parakeet = ParakeetModel::new(directory.join("parakeet"), true).unwrap();
        let transcribe = |parakeet: &mut ParakeetModel, samples: &[f32]| {
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_n_threads(2);
            params.set_language(Some("en"));
            params.set_no_timestamps(true);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            let state = whisper.transcribe(params, samples, false).unwrap();
            let whisper_text = (0..state.full_n_segments().unwrap())
                .map(|index| state.full_get_segment_text_lossy(index).unwrap())
                .collect::<Vec<_>>()
                .join(" ");
            let result = parakeet.transcribe_samples(samples.to_vec()).unwrap();
            assert_eq!(result.tokens.len(), result.timestamps.len());
            assert!(result.timestamps.windows(2).all(|w| w[0] <= w[1]));
            assert!(result
                .timestamps
                .iter()
                .all(|&t| t >= 0. && t <= samples.len() as f32 / 16000.));
            (whisper_text, result.text)
        };

        for stem in ["luma", "novera", "control"] {
            let bytes = fs::read(directory.join(format!("{stem}.f32"))).unwrap();
            let samples: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|sample| f32::from_le_bytes(sample.try_into().unwrap()))
                .collect();
            *PHRASES.write().unwrap() = Arc::from([]);
            assert_eq!(whisper::beam_size(1, Some("en"), !snapshot().is_empty()), 1);
            let without = transcribe(&mut parakeet, &samples);
            *PHRASES.write().unwrap() = Arc::from(["Luma Zentro".into(), "Novera Systems".into()]);
            assert_eq!(whisper::beam_size(1, Some("en"), !snapshot().is_empty()), 2);
            assert_eq!(
                whisper::beam_size(1, Some("auto-translate"), !snapshot().is_empty()),
                1
            );
            assert_eq!(whisper::beam_size(5, None, !snapshot().is_empty()), 5);
            let with = transcribe(&mut parakeet, &samples);
            eprintln!("{stem} without {without:?}, with {with:?}");
            if stem != "control" {
                let expected = match stem {
                    "luma" => "We use Luma Zentro in the office.",
                    "novera" => "Today we met with Novera Systems about our project.",
                    _ => unreachable!(),
                };
                let mut params = FullParams::new(SamplingStrategy::BeamSearch {
                    beam_size: 2,
                    patience: 1.0,
                });
                params.set_n_threads(2);
                params.set_language(Some("en"));
                params.set_temperature(0.3);
                params.set_no_timestamps(true);
                params.set_token_timestamps(true);
                params.set_suppress_blank(true);
                params.set_suppress_non_speech_tokens(true);
                params.set_max_len(200);
                params.set_no_speech_thold(0.55);
                params.set_print_progress(false);
                params.set_print_realtime(false);
                let beam = whisper.transcribe(params, &samples, false).unwrap();
                let beam_text = (0..beam.full_n_segments().unwrap())
                    .map(|i| beam.full_get_segment_text_lossy(i).unwrap())
                    .collect::<Vec<_>>()
                    .join(" ");
                eprintln!("{stem} greedy {with:?}, beam {beam_text}");
                assert_eq!(with.0.trim(), expected);
                assert_eq!(with.1.trim(), expected);
                assert_eq!(beam_text.trim(), expected);
                let desktop = runtime
                    .block_on(engine.transcribe_audio(samples.clone(), Some("en".into())))
                    .unwrap();
                assert_eq!(desktop.trim(), expected, "desktop settings for {stem}");
                let (live, _, _) = runtime
                    .block_on(
                        engine.transcribe_audio_with_confidence(samples.clone(), Some("en".into())),
                    )
                    .unwrap();
                assert_eq!(live.trim(), expected, "live settings for {stem}");
            }
            *PHRASES.write().unwrap() = Arc::from([]);
            let cleared = transcribe(&mut parakeet, &samples);
            assert!(!without.0.trim().is_empty() && !without.1.trim().is_empty());
            assert!(!with.0.trim().is_empty() && !with.1.trim().is_empty());
            assert_eq!(cleared, without);
            if stem == "luma" {
                assert!(
                    with.0.contains("Luma Zentro"),
                    "Whisper missed the configured spelling: {}",
                    with.0
                );
                assert!(
                    with.1.contains("Luma Zentro"),
                    "Parakeet missed the configured spelling: {}",
                    with.1
                );
            }
            if stem == "novera" {
                assert!(with.0.contains("Novera Systems"), "{with:?}");
                assert!(with.1.contains("Novera Systems"), "{with:?}");
            }
            if stem == "control" {
                assert_eq!(with, without);
            }
        }
        *PHRASES.write().unwrap() = original;
    }

    #[cfg(feature = "vocabulary-model-tests")]
    #[test]
    fn multilingual_catalog_model_preserves_names_context_and_clearing() {
        use whisper_rs::{WhisperContext, WhisperContextParameters};

        let _guard = SAVE.lock().unwrap();
        let original = snapshot();
        let directory = PathBuf::from(std::env::var_os("MEET_HOTWORD_TEST_DIR").unwrap());
        let models = tempfile::tempdir().unwrap();
        let artifact = models.path().join("ggml-tiny-q5_1.bin");
        fs::copy(directory.join("ggml-tiny-q5_1.bin"), &artifact).unwrap();
        let context = WhisperContext::new_with_params(
            artifact.to_str().unwrap(),
            WhisperContextParameters {
                use_gpu: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(context.is_multilingual(), "wrong Whisper catalog artifact");
        drop(context);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let engine = crate::whisper_engine::WhisperEngine::new_with_models_dir(Some(
            models.path().to_path_buf(),
        ))
        .unwrap();
        runtime.block_on(async {
            engine.discover_models().await.unwrap();
            engine.load_model("tiny-q5_1").await.unwrap();
        });
        let decode = |samples: &[f32]| {
            runtime.block_on(async {
                let desktop = engine
                    .transcribe_audio(samples.to_vec(), Some("en".into()))
                    .await
                    .unwrap();
                let (live, _, _) = engine
                    .transcribe_audio_with_confidence(samples.to_vec(), Some("en".into()))
                    .await
                    .unwrap();
                [desktop, live]
            })
        };
        for (stem, expected) in [
            ("luma", Some("We use Luma Zentro in the office.")),
            (
                "novera",
                Some("Today we met with Novera Systems about our project."),
            ),
            ("control", None),
        ] {
            let bytes = fs::read(directory.join(format!("{stem}.f32"))).unwrap();
            let samples: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
                .collect();
            *PHRASES.write().unwrap() = Arc::from([]);
            let baseline = decode(&samples);
            *PHRASES.write().unwrap() = Arc::from(["Luma Zentro".into(), "Novera Systems".into()]);
            let hinted = decode(&samples);
            *PHRASES.write().unwrap() = Arc::from([]);
            let cleared = decode(&samples);
            eprintln!("multilingual {stem} before {baseline:?}, with hints {hinted:?}");
            assert_eq!(cleared, baseline, "stale bias on {stem}");
            for text in &baseline {
                assert!(!text.trim().is_empty(), "empty baseline for {stem}");
            }
            match expected {
                Some(sentence) => {
                    for text in &hinted {
                        assert_eq!(text.trim(), sentence, "catalog decode for {stem}");
                    }
                }
                None => assert_eq!(hinted, baseline, "hints changed unrelated speech"),
            }
        }
        *PHRASES.write().unwrap() = original;
    }
}
