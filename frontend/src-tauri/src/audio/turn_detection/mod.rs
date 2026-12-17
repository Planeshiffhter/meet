mod detector;
mod model;

use detector::{TurnChunkResult, TurnDetector, TurnIntent, TurnOptions, MAX_CHUNK_SAMPLES};
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Manager, Runtime, State};
use tokio::sync::Mutex;

struct LiveStream {
    id: String,
    detector: Arc<Mutex<TurnDetector>>,
}

#[derive(Default)]
pub(crate) struct Service {
    model_install: Mutex<()>,
    stream: Mutex<Option<LiveStream>>,
    opening: Mutex<()>,
}

fn model_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| {
            dir.join("models")
                .join("turn-detection")
                .join(model::MODEL_FILE)
        })
        .map_err(|_| "Could not find the turn detection model directory.".into())
}

#[tauri::command]
pub(crate) async fn turn_detection_model_installed<R: Runtime>(
    app: AppHandle<R>,
) -> Result<bool, String> {
    let path = model_path(&app)?;
    tokio::task::spawn_blocking(move || model::read_model(&path).is_ok())
        .await
        .map_err(|_| "Could not verify the Smart Turn model.".into())
}

#[tauri::command]
pub(crate) async fn install_turn_detection_model<R: Runtime>(
    app: AppHandle<R>,
    service: State<'_, Service>,
) -> Result<(), String> {
    let _guard = service
        .model_install
        .try_lock()
        .map_err(|_| "Smart Turn is already downloading.")?;
    let path = model_path(&app)?;
    if turn_detection_model_installed(app).await? {
        return Ok(());
    }
    model::download_model(&path)
        .await
        .map_err(|_| "Could not download and verify the Smart Turn model.".into())
}

#[tauri::command]
pub(crate) async fn open_turn_detection<R: Runtime>(
    app: AppHandle<R>,
    service: State<'_, Service>,
    options: Option<TurnOptions>,
) -> Result<String, String> {
    let options = options.unwrap_or_default().validate()?;
    let _guard = service
        .opening
        .try_lock()
        .map_err(|_| "Turn detection is already opening.")?;
    if service.stream.lock().await.is_some() {
        return Err("Close the current turn detection stream before opening another.".into());
    }
    let path = model_path(&app)?;
    let detector = tokio::task::spawn_blocking(move || TurnDetector::open(&path, options))
        .await
        .map_err(|_| "Could not start turn detection.")?
        .map_err(|_| {
            "Could not open Smart Turn and Silero. Verify the pinned model and ONNX Runtime."
        })?;
    let id = uuid::Uuid::new_v4().to_string();
    *service.stream.lock().await = Some(LiveStream {
        id: id.clone(),
        detector: Arc::new(Mutex::new(detector)),
    });
    Ok(id)
}

#[tauri::command]
pub(crate) async fn push_turn_audio(
    service: State<'_, Service>,
    stream_id: String,
    start_sample: u64,
    samples: Vec<f32>,
    turn_intent: Option<TurnIntent>,
) -> Result<TurnChunkResult, String> {
    if samples.is_empty()
        || samples.len() > MAX_CHUNK_SAMPLES
        || samples.iter().any(|sample| !(-1.0..=1.0).contains(sample))
    {
        return Err("Send 1 to 1600 normalized mono samples at 16 kHz per call.".into());
    }
    process(
        &service,
        stream_id,
        start_sample,
        Some((samples, turn_intent.unwrap_or_default())),
    )
    .await
}

#[tauri::command]
pub(crate) async fn finish_turn_detection(
    service: State<'_, Service>,
    stream_id: String,
    start_sample: u64,
) -> Result<TurnChunkResult, String> {
    process(&service, stream_id, start_sample, None).await
}

async fn process(
    service: &Service,
    stream_id: String,
    start_sample: u64,
    samples: Option<(Vec<f32>, TurnIntent)>,
) -> Result<TurnChunkResult, String> {
    let finishing = samples.is_none();
    let mut detector = service
        .stream
        .lock()
        .await
        .as_ref()
        .filter(|stream| stream.id == stream_id)
        .ok_or("The turn detection stream is closed.")?
        .detector
        .clone()
        .try_lock_owned()
        .map_err(|_| "Wait for the previous audio chunk to finish.")?;
    // Keep the detector locked until the result is committed. A stale cursor
    // leaves the stream available for a retry, and cancellation wins over work.
    let (_detector, result) = tokio::task::spawn_blocking(move || {
        let result = match samples {
            Some((chunk, intent)) => detector.ingest_with_intent(start_sample, &chunk, intent),
            None => detector.finish(start_sample),
        };
        (detector, result)
    })
    .await
    .map_err(|_| "Turn detection audio processing failed.")?;
    let mut active = service.stream.lock().await;
    if !active.as_ref().is_some_and(|stream| stream.id == stream_id) {
        return Err("The turn detection stream is closed.".into());
    }
    if finishing && result.is_ok() {
        active.take();
    }
    result
}

#[tauri::command]
pub(crate) async fn close_turn_detection(
    service: State<'_, Service>,
    stream_id: String,
) -> Result<(), String> {
    let mut active = service.stream.lock().await;
    if active.as_ref().is_some_and(|stream| stream.id == stream_id) {
        active.take();
        return Ok(());
    }
    Err("The turn detection stream is closed.".into())
}
