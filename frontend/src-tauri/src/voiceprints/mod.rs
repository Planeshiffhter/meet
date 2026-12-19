mod media;
mod model;
mod vault;

use crate::{
    audio::{constants::AUDIO_EXTENSIONS, retranscription::find_audio_file},
    database::repositories::meeting::MeetingsRepository,
    state::AppState,
};
use serde::Serialize;
use sqlx::SqlitePool;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{Mutex, Semaphore};
use zeroize::Zeroizing;

static CHANGES: Mutex<()> = Mutex::const_new(());
static INSTALLING: Mutex<()> = Mutex::const_new(());
static INFERENCE: Semaphore = Semaphore::const_new(1);
static REVISION: AtomicU64 = AtomicU64::new(0);

const VAULT_DISABLED: &str = "Enable voice profiles in Transcript settings first.";
const VAULT_CHANGED: &str = "Voice profiles changed while this request was running. Try again.";
const DB_ERROR: &str = "Could not access voice profiles in the local database.";
const BATCH_SIZE: usize = 12;
const MODEL_ERROR: &str =
    "Could not open the verified speaker models. Download them from Transcript settings.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    enabled: bool,
    model_installed: bool,
    consent: &'static str,
    consent_version: u32,
    batch_size: usize,
}

#[derive(Serialize)]
pub(crate) struct VoiceProfile {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MatchBatch {
    suggestions: Vec<Suggestion>,
    analyzed: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Suggestion {
    segment_id: String,
    name: String,
}

fn model_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| {
            dir.join("models")
                .join("voiceprints")
                .join(model::MODEL_FILE)
        })
        .map_err(|_| "Could not access the local speaker model directory.".into())
}

async fn read_vault(pool: &SqlitePool) -> Result<Option<Vec<u8>>, String> {
    sqlx::query_scalar("SELECT sealed_profiles FROM voiceprint_vault WHERE id = 1")
        .fetch_optional(pool)
        .await
        .map_err(|_| DB_ERROR.into())
}

async fn run_blocking<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|_| "Voice profile processing failed.")?
}

async fn unlock(
    pool: &SqlitePool,
    passphrase: Zeroizing<String>,
) -> Result<(u64, Vec<vault::Profile>, Zeroizing<String>), String> {
    vault::validate_passphrase(&passphrase)?;
    let (revision, sealed) = {
        let _guard = CHANGES.lock().await;
        (
            REVISION.load(Ordering::Acquire),
            read_vault(pool).await?.ok_or(VAULT_DISABLED)?,
        )
    };
    run_blocking(move || Ok((revision, vault::open(&sealed, &passphrase)?, passphrase))).await
}

fn require_revision(revision: u64) -> Result<(), String> {
    if REVISION.load(Ordering::Acquire) != revision {
        return Err(VAULT_CHANGED.into());
    }
    Ok(())
}

fn notify_changed<R: Runtime>(app: &AppHandle<R>) {
    REVISION.fetch_add(1, Ordering::AcqRel);
    let _ = app.emit("voiceprints-changed", ());
}

async fn replace_vault<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    revision: u64,
    sealed: Vec<u8>,
) -> Result<(), String> {
    let _guard = CHANGES.lock().await;
    require_revision(revision)?;
    let updated = sqlx::query("UPDATE voiceprint_vault SET sealed_profiles = ? WHERE id = 1")
        .bind(sealed)
        .execute(pool)
        .await
        .map_err(|_| DB_ERROR)?;
    if updated.rows_affected() != 1 {
        return Err(VAULT_DISABLED.into());
    }
    notify_changed(app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn voiceprint_status<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<Status, String> {
    let enabled = read_vault(state.db_manager.pool()).await?.is_some();
    Ok(Status {
        enabled,
        model_installed: enabled && model::cached_model_is_valid(model_path(&app)?).await,
        consent: vault::CONSENT,
        consent_version: vault::CONSENT_VERSION,
        batch_size: BATCH_SIZE,
    })
}

#[tauri::command]
pub(crate) async fn enable_voiceprints<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    passphrase: String,
) -> Result<(), String> {
    let passphrase = Zeroizing::new(passphrase);
    vault::validate_passphrase(&passphrase)?;
    let revision = REVISION.load(Ordering::Acquire);
    let sealed = run_blocking(move || vault::seal(&[], &passphrase)).await?;
    let _guard = CHANGES.lock().await;
    create_vault(state.db_manager.pool(), revision, sealed).await?;
    notify_changed(&app);
    Ok(())
}

// Called under CHANGES, which remains held until the revision is published.
async fn create_vault(pool: &SqlitePool, revision: u64, sealed: Vec<u8>) -> Result<(), String> {
    // A disable or another vault change may have completed while sealing.
    require_revision(revision)?;
    let created = sqlx::query("INSERT INTO voiceprint_vault (id, sealed_profiles) VALUES (1, ?) ON CONFLICT(id) DO NOTHING")
        .bind(sealed).execute(pool).await.map_err(|_| DB_ERROR)?;
    if created.rows_affected() != 1 {
        return Err("Voice profiles are already enabled.".into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn disable_voiceprints<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    confirmed: bool,
) -> Result<(), String> {
    if !confirmed {
        return Err("Confirm that you want to disable and delete all voice profiles.".into());
    }
    let _guard = CHANGES.lock().await;
    sqlx::query("DELETE FROM voiceprint_vault WHERE id = 1")
        .execute(state.db_manager.pool())
        .await
        .map_err(|_| DB_ERROR)?;
    notify_changed(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn install_voiceprint_model<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let _guard = INSTALLING
        .try_lock()
        .map_err(|_| "The speaker model is already downloading.")?;
    read_vault(state.db_manager.pool())
        .await?
        .ok_or(VAULT_DISABLED)?;
    model::download_model(&model_path(&app)?)
        .await
        .map_err(|_| "Could not download and verify the speaker models.".into())
}

#[tauri::command]
pub(crate) async fn list_voiceprints(
    state: State<'_, AppState>,
    passphrase: String,
) -> Result<Vec<VoiceProfile>, String> {
    let (revision, profiles, _) =
        unlock(state.db_manager.pool(), Zeroizing::new(passphrase)).await?;
    require_revision(revision)?;
    Ok(profiles
        .iter()
        .map(|profile| VoiceProfile {
            id: profile.id.clone(),
            name: profile.name.clone(),
        })
        .collect())
}

#[tauri::command]
pub(crate) async fn enroll_voiceprint<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    passphrase: String,
    name: String,
    signature: String,
    consent_version: u32,
    confirmed: bool,
) -> Result<Option<VoiceProfile>, String> {
    let passphrase = Zeroizing::new(passphrase);
    let signature = Zeroizing::new(signature);
    vault::validate_consent(&name, &signature, consent_version, confirmed)?;
    let _permit = INFERENCE
        .try_acquire()
        .map_err(|_| "A voice profile operation is already running.")?;
    let pool = state.db_manager.pool();
    let (revision, mut profiles, passphrase) = unlock(pool, passphrase).await?;
    if profiles.len() >= vault::MAX_PROFILES {
        return Err(format!(
            "A maximum of {} voice profiles can be enrolled.",
            vault::MAX_PROFILES
        ));
    }
    let name = name.trim().to_string();
    if profiles
        .iter()
        .any(|profile| profile.name.to_lowercase() == name.to_lowercase())
    {
        return Err("A voice profile with that display name already exists.".into());
    }
    let model_path = model_path(&app)?;
    if !model::cached_model_is_valid(model_path.clone()).await {
        return Err(MODEL_ERROR.into());
    }
    let dialog = app.clone();
    let selected = run_blocking(move || {
        Ok(dialog
            .dialog()
            .file()
            .set_title("Choose your consented voice sample")
            .add_filter("Audio Files", AUDIO_EXTENSIONS)
            .blocking_pick_file())
    })
    .await?;
    let Some(file) = selected else {
        return Ok(None);
    };
    let file = file
        .into_path()
        .map_err(|_| "Choose an audio file stored on this device.")?;
    require_revision(revision)?;
    let samples = media::decode_clip(&file, 0.0, model::MAX_SECONDS).await?;
    let id = uuid::Uuid::new_v4().to_string();
    let result = VoiceProfile {
        id: id.clone(),
        name: name.clone(),
    };
    let sealed = run_blocking(move || {
        let mut model = model::SpeakerModel::open(&model_path).map_err(|_| MODEL_ERROR)?;
        let embedding = model.embed(&samples)
            .map_err(|_| "Could not compute a voiceprint from the selected sample.")?
            .ok_or("Choose a sample with at least two seconds of clear, single-speaker audio at the start.")?;
        let ecapa = model.ecapa_embedding(&samples)
            .map_err(|_| "Could not compute the ECAPA voiceprint.")?;
        profiles.push(vault::Profile {
            id,
            name,
            signature: signature.trim().to_string(),
            consent_version,
            signed_at: chrono::Utc::now(),
            embedding,
            ecapa: Some(ecapa),
        });
        vault::seal(&profiles, &passphrase)
    }).await?;
    replace_vault(&app, pool, revision, sealed).await?;
    Ok(Some(result))
}

#[tauri::command]
pub(crate) async fn delete_voiceprint<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    passphrase: String,
    profile_id: String,
) -> Result<(), String> {
    let pool = state.db_manager.pool();
    let (revision, mut profiles, passphrase) = unlock(pool, Zeroizing::new(passphrase)).await?;
    let initial = profiles.len();
    profiles.retain(|profile| profile.id != profile_id);
    if profiles.len() == initial {
        return Err("That voice profile no longer exists.".into());
    }
    let sealed = run_blocking(move || vault::seal(&profiles, &passphrase)).await?;
    replace_vault(&app, pool, revision, sealed).await
}

async fn recording_path(pool: &SqlitePool, meeting_id: &str) -> Result<PathBuf, String> {
    let folder = MeetingsRepository::get_meeting_metadata(pool, meeting_id)
        .await
        .map_err(|_| "Could not read the saved meeting.")?
        .and_then(|meeting| meeting.folder_path)
        .ok_or("This meeting has no saved recording folder.")?;
    run_blocking(move || {
        let folder = std::fs::canonicalize(folder)
            .map_err(|_| "The saved recording folder is unavailable.")?;
        let path = find_audio_file(&folder)
            .and_then(|path| Ok(path.canonicalize()?))
            .map_err(|_| "This meeting has no accessible local recording.")?;
        if !path.starts_with(&folder) || !path.is_file() {
            return Err("This meeting has no accessible local recording.".into());
        }
        Ok(path)
    })
    .await
}

async fn segment_excerpt(
    pool: &SqlitePool,
    meeting: &str,
    id: &str,
) -> Result<Option<(f64, f64)>, String> {
    let (start, end): (Option<f64>, Option<f64>) = sqlx::query_as(
        "SELECT audio_start_time, audio_end_time FROM transcripts WHERE meeting_id = ? AND id = ?",
    )
    .bind(meeting)
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|_| "Could not read the selected transcript segments.")?
    .ok_or("A selected transcript segment no longer belongs to this meeting.")?;
    Ok(start
        .zip(end)
        .and_then(|(start, end)| media::excerpt(start, end)))
}

// Use saved timings across the meeting, independent of the visible transcript page.
// Only IDs cross the IPC boundary. Each batch rechecks membership before decoding.
async fn eligible_ids(pool: &SqlitePool, meeting_id: &str) -> Result<Vec<String>, String> {
    sqlx::query_scalar(
        "SELECT id FROM transcripts WHERE meeting_id = ? AND audio_start_time >= 0
         AND audio_end_time - audio_start_time >= ? ORDER BY audio_start_time, id",
    )
    .bind(meeting_id)
    .bind(model::MIN_SECONDS)
    .fetch_all(pool)
    .await
    .map_err(|_| "Could not read the saved transcript segments.".into())
}

fn require_permission(confirmed: bool) -> Result<(), String> {
    if confirmed {
        Ok(())
    } else {
        Err("Confirm that you have permission to match speakers in this recording.".into())
    }
}

#[tauri::command]
pub(crate) async fn voiceprint_segment_ids(
    state: State<'_, AppState>,
    meeting_id: String,
    confirmed: bool,
) -> Result<Vec<String>, String> {
    require_permission(confirmed)?;
    let pool = state.db_manager.pool();
    read_vault(pool).await?.ok_or(VAULT_DISABLED)?;
    eligible_ids(pool, &meeting_id).await
}

#[tauri::command]
pub(crate) async fn match_voiceprints<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    passphrase: String,
    meeting_id: String,
    segment_ids: Vec<String>,
    confirmed: bool,
) -> Result<MatchBatch, String> {
    let passphrase = Zeroizing::new(passphrase);
    require_permission(confirmed)?;
    if segment_ids.is_empty() || segment_ids.len() > BATCH_SIZE {
        return Err("Select a supported batch of transcript segments.".into());
    }
    let _permit = INFERENCE
        .try_acquire()
        .map_err(|_| "A voice profile operation is already running.")?;
    let pool = state.db_manager.pool();
    let (revision, profiles, _) = unlock(pool, passphrase).await?;
    if profiles.is_empty() {
        return Err("Enroll at least one voice profile in Transcript settings first.".into());
    }
    let path = recording_path(pool, &meeting_id).await?;
    let model_path = model_path(&app)?;
    let model = run_blocking(move || {
        model::SpeakerModel::open(&model_path).map_err(|_| MODEL_ERROR.to_string())
    })
    .await?;
    let mut clips = Vec::with_capacity(segment_ids.len());
    let mut unique_ids = std::collections::HashSet::with_capacity(segment_ids.len());
    for id in segment_ids {
        require_revision(revision)?;
        if !unique_ids.insert(id.clone()) {
            continue;
        }
        if let Some((start, duration)) = segment_excerpt(pool, &meeting_id, &id).await? {
            clips.push((id, media::decode_clip(&path, start, duration).await?));
        }
    }
    let result = run_blocking(move || {
        let mut model = model;
        let mut analyzed = 0;
        let mut suggestions = Vec::new();
        for (id, samples) in clips {
            require_revision(revision)?;
            let Some(embedding) = model
                .embed(&samples)
                .map_err(|_| "Could not analyze a saved transcript excerpt.")?
            else {
                continue;
            };
            analyzed += 1;
            let embedding = Zeroizing::new(embedding);
            let ecapa = Zeroizing::new(
                model
                    .ecapa_embedding(&samples)
                    .map_err(|_| "Could not verify a saved transcript excerpt.")?,
            );
            if let Some(profile) = vault::verified_match(&profiles, &embedding, &ecapa) {
                suggestions.push(Suggestion {
                    segment_id: id,
                    name: profile.name.clone(),
                });
            }
        }
        Ok(MatchBatch {
            suggestions,
            analyzed,
        })
    })
    .await?;
    require_revision(revision)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_late_enable_cannot_recreate_a_revoked_vault() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let _guard = CHANGES.lock().await;
        let before = REVISION.load(Ordering::Acquire);
        // The enable operation began sealing before another window opted out.
        // A disable invalidates pending operations even when no row exists.
        let pending = create_vault(&pool, before, vec![1, 2, 3]);
        REVISION.fetch_add(1, Ordering::AcqRel);
        assert_eq!(pending.await.unwrap_err(), VAULT_CHANGED);
        assert_eq!(read_vault(&pool).await.unwrap(), None);

        let current = REVISION.load(Ordering::Acquire);
        create_vault(&pool, current, vec![4, 5]).await.unwrap();
        assert!(create_vault(&pool, current, vec![6]).await.is_err());
        assert_eq!(read_vault(&pool).await.unwrap(), Some(vec![4, 5]));
    }

    #[tokio::test]
    async fn migration_defaults_off_and_segments_are_scoped_to_the_meeting() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        assert!(read_vault(&pool).await.unwrap().is_none());
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('a', 'A', '', ''), ('b', 'B', '', '')")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES ('sample', 'a', 'Synthetic', '', 3, 11), ('untimed', 'a', 'Synthetic', '', NULL, NULL)")
            .execute(&pool).await.unwrap();
        assert_eq!(
            segment_excerpt(&pool, "a", "sample").await.unwrap(),
            Some((5.0, 4.0))
        );
        assert_eq!(segment_excerpt(&pool, "a", "untimed").await.unwrap(), None);
        assert!(segment_excerpt(&pool, "b", "sample").await.is_err());
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES
            ('late', 'a', '', '', 3600, 3602), ('short', 'a', '', '', 1, 2),
            ('negative', 'a', '', '', -1, 5), ('other', 'b', '', '', 1, 6)")
            .execute(&pool).await.unwrap();
        assert_eq!(eligible_ids(&pool, "a").await.unwrap(), ["sample", "late"]);
        assert_eq!(eligible_ids(&pool, "b").await.unwrap(), ["other"]);
        assert!(require_permission(false).is_err());
    }

    #[tokio::test]
    async fn ffmpeg_decodes_a_bounded_local_meeting_excerpt() {
        let audio = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/he_aac_48k_5s.m4a");
        let decoded = media::decode_clip(&audio, 1.25, 2.0).await.unwrap();
        assert_eq!(decoded.len(), 2 * model::SAMPLE_RATE);
        assert!(decoded.iter().all(|value| value.is_finite()));
    }

    #[cfg(feature = "voiceprints-model-tests")]
    #[test]
    fn pinned_model_matches_a_returning_synthetic_voice_and_rejects_another() {
        let fixture = PathBuf::from(std::env::var_os("MEET_VOICEPRINT_TEST_DIR").unwrap());
        let mut model = model::SpeakerModel::open(&fixture.join(model::MODEL_FILE)).unwrap();
        let mut embed = |file: &str| {
            let samples: Vec<f32> = std::fs::read(fixture.join(file))
                .unwrap()
                .chunks_exact(4)
                .map(|sample| f32::from_le_bytes(sample.try_into().unwrap()))
                .collect();
            model
                .embed(&samples[..(4 * model::SAMPLE_RATE).min(samples.len())])
                .unwrap()
                .unwrap()
        };
        let enrolled = embed("speaker-a-first.f32");
        let returning = embed("speaker-a-second.f32");
        let other = embed("speaker-b.f32");
        let cosine = |right: &[f32]| enrolled.iter().zip(right).map(|(a, b)| a * b).sum::<f32>();
        eprintln!(
            "Synthetic same-voice cosine {:.3}, unrelated-voice cosine {:.3}",
            cosine(&returning),
            cosine(&other)
        );
        let mut profiles = [vault::test_profile("Synthetic A", enrolled)];
        assert_eq!(
            vault::best_match(&profiles, &returning).unwrap().name,
            "Synthetic A"
        );
        assert!(vault::best_match(&profiles, &other).is_none());
        let mut ecapa = |file: &str, seconds: usize| {
            let data: Vec<f32> = std::fs::read(fixture.join(file))
                .unwrap()
                .chunks_exact(4)
                .map(|sample| f32::from_le_bytes(sample.try_into().unwrap()))
                .collect();
            model
                .ecapa_embedding(&data[..seconds * model::SAMPLE_RATE])
                .unwrap()
        };
        let a = ecapa("speaker-a-first.f32", 4);
        let b = ecapa("speaker-a-second.f32", 4);
        let c = ecapa("speaker-b.f32", 4);
        // Independent centered Slaney mel front end and ONNX Runtime.
        let similarity = |v: &[f32]| a.iter().zip(v).map(|(x, y)| x * y).sum::<f32>();
        eprintln!(
            "ECAPA returning {:.3}, unrelated {:.3}",
            similarity(&b),
            similarity(&c)
        );
        assert!((similarity(&b) - 0.83723).abs() < 0.003);
        assert!((similarity(&c) - 0.75476).abs() < 0.003);
        profiles[0].ecapa = Some(a);
        assert_eq!(
            vault::verified_match(&profiles, &returning, &b)
                .unwrap()
                .name,
            "Synthetic A"
        );
        assert!(vault::verified_match(&profiles, &other, &c).is_none());
        assert!(vault::verified_match(&profiles, &returning, &c).is_none());
        // In the first two seconds of these fixtures, the competing voice
        // is closer to the speaker than the genuine second sample. Even
        // a strong WeSpeaker score must not turn that into a suggestion.
        let short = ecapa("speaker-a-first.f32", 2);
        let same = ecapa("speaker-a-second.f32", 2);
        let rival = ecapa("speaker-b.f32", 2);
        let score = |v: &[f32]| short.iter().zip(v).map(|(a, b)| a * b).sum::<f32>();
        assert!(score(&rival) > score(&same));
        profiles[0].ecapa = Some(short);
        assert!(vault::verified_match(&profiles, &returning, &rival).is_none());
        assert!(model.ecapa_embedding(&[0.0; 64000]).is_err());
        assert!(model
            .embed(&vec![0.0; 4 * model::SAMPLE_RATE])
            .unwrap()
            .is_none());
    }
}
