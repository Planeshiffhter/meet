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

pub(crate) fn parakeet_bias(vocab: &[String], blank: i32) -> Option<TokenBias> {
    let phrases = snapshot();
    if phrases.is_empty() {
        return None;
    }
    let pieces = vocab.iter().enumerate().filter_map(|(id, piece)| {
        (id as i32 != blank && !piece.trim_start().starts_with('<'))
            .then_some((id as i32, piece.as_bytes()))
    });
    let trie = trie::spelling_phrases(pieces, &phrases);
    (!trie.is_empty()).then_some(trie)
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

    #[test]
    #[ignore = "requires local Whisper and Parakeet models and synthetic audio from MEET_HOTWORD_TEST_DIR"]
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
            let parakeet_text = parakeet.transcribe_samples(samples.to_vec()).unwrap().text;
            (whisper_text, parakeet_text)
        };

        for stem in ["luma", "novera", "control"] {
            let bytes = fs::read(directory.join(format!("{stem}.f32"))).unwrap();
            let samples: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|sample| f32::from_le_bytes(sample.try_into().unwrap()))
                .collect();
            *PHRASES.write().unwrap() = Arc::from([]);
            let without = transcribe(&mut parakeet, &samples);
            *PHRASES.write().unwrap() = Arc::from(["Luma Zentro".into(), "Novera Systems".into()]);
            let with = transcribe(&mut parakeet, &samples);
            *PHRASES.write().unwrap() = Arc::from([]);
            let cleared = transcribe(&mut parakeet, &samples);
            eprintln!("{stem} without {without:?}, with {with:?}");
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
            if stem == "control" {
                assert_eq!(with, without);
            }
        }
        *PHRASES.write().unwrap() = original;
    }
}
