//! Authenticated loopback transport. SQLite is authoritative for event replay.
use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, State},
    response::{IntoResponse, Response},
    routing::any,
    Router,
};
use futures_util::stream;
use http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use meet_auth_guard::{MeetAuthGuard, SigningSecret};
use meet_feature_common::{
    sha256_hex, validate_dag_acyclic, ApiResponse, FeatureSpec, SingleFeatureApp,
    SingleFeatureRepository,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
    SqlitePool,
};
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::sync::{broadcast, Semaphore};
use tower_http::{cors::CorsLayer, timeout::TimeoutLayer};

pub const PIPELINES: FeatureSpec = FeatureSpec {
    code: "operations.pipelines",
    prefix: "meet_ops",
    table_name: "meet_ops_pipelines",
    event_type: "com.sonora.meet.pipeline.v1",
    primary_route: "/api/v2/meet/pipelines",
    alias_route: "/api/v2/meet/ops-pipelines",
};
pub const MIGRATION: &str = include_str!("../migrations/0001_pipelines.sql");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pipeline {
    name: String,
    edges: Vec<(String, String)>,
}

pub fn evaluate(
    payload: &Value,
    _: &str,
    _: &SigningSecret,
    degraded: bool,
) -> Result<(Value, String), String> {
    let Pipeline { name, edges } = serde_json::from_value(payload.clone())
        .map_err(|_| "Expected name and pairs of step names")?;
    let valid = |s: &str| {
        !s.trim().is_empty() && s.trim() == s && s.len() <= 80 && !s.chars().any(char::is_control)
    };
    if !valid(&name)
        || edges.is_empty()
        || edges.len() > 128
        || edges.iter().any(|(a, b)| !valid(a) || !valid(b))
    {
        return Err(
            "Use a name and 1 to 128 edges with nonempty step names of at most 80 bytes".into(),
        );
    }
    let order = validate_dag_acyclic(&edges)?;
    let checksum = sha256_hex(&serde_json::to_vec(payload).map_err(|e| e.to_string())?);
    Ok((
        json!({"name":name, "order":order,"degraded":degraded}),
        checksum,
    ))
}

pub async fn database(path: &Path) -> Result<SqlitePool, sqlx::Error> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(3));
    SqlitePoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(4))
        .connect_with(options)
        .await
}

pub async fn pipelines(
    pool: SqlitePool,
    key: SigningSecret,
    previous: Option<SigningSecret>,
) -> Result<SingleFeatureApp, Box<dyn std::error::Error>> {
    let mut auth = MeetAuthGuard::new(pool.clone(), key.clone()).await?;
    if let Some(old) = previous {
        auth = auth.with_previous(old)?;
    }
    let repo = SingleFeatureRepository::new(pool, PIPELINES, MIGRATION).await?;
    Ok(SingleFeatureApp::new(
        Arc::new(auth),
        Arc::new(repo),
        key,
        60.0,
        5.0,
        evaluate,
    ))
}

#[derive(Clone)]
struct Service {
    app: Arc<SingleFeatureApp>,
    streams: Arc<Semaphore>,
}

pub fn router(app: SingleFeatureApp) -> Router {
    let spec = app.repo.spec();
    let mut router = Router::new();
    for route in [spec.primary_route, spec.alias_route] {
        router = router
            .route(route, any(serve))
            .route(&format!("{route}/{{record}}"), any(serve));
    }
    let origins = [
        "http://localhost:3118",
        "http://127.0.0.1:3118",
        "tauri://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
    ]
    .map(HeaderValue::from_static);
    router
        .with_state(Service {
            app: Arc::new(app),
            streams: Arc::new(Semaphore::new(64)),
        })
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(10),
        ))
        .layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods([Method::GET, Method::PATCH, Method::POST, Method::DELETE])
                .allow_headers([
                    http::header::AUTHORIZATION,
                    http::header::CONTENT_TYPE,
                    http::HeaderName::from_static("x-api-key"),
                    http::HeaderName::from_static("idempotency-key"),
                    http::HeaderName::from_static("last-event-id"),
                ]),
        )
}

fn response(r: ApiResponse) -> Response {
    (r.status, r.headers, r.body).into_response()
}

async fn serve(
    State(service): State<Service>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if matches!(method, Method::POST | Method::PATCH)
        && headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.split(';').next())
            .is_none_or(|s| !s.trim().eq_ignore_ascii_case("application/json"))
    {
        return response(ApiResponse::json(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({"error":"json_required"}),
        ));
    }
    let app = service.app;
    let rx = app.repo.subscribe();
    let initial = app
        .handle_request(method, uri.path(), &headers, &body)
        .await;
    if initial.status != StatusCode::OK || !uri.path().ends_with("/stream") {
        return response(initial);
    }
    let Ok(permit) = service.streams.try_acquire_owned() else {
        return response(ApiResponse::json(
            StatusCode::TOO_MANY_REQUESTS,
            json!({"error":"stream_capacity"}),
        ));
    };
    let cursor = initial
        .body
        .lines()
        .filter_map(|line| line.strip_prefix("id: "))
        .next_back()
        .or_else(|| headers.get("last-event-id").and_then(|h| h.to_str().ok()))
        .map(str::to_owned);
    let data = Live {
        app,
        headers,
        cursor,
        rx,
        first: Some(initial.body),
        _permit: permit,
    };
    let chunks = stream::unfold(data, |mut state| async move {
        match state.next_frame().await {
            Ok(Some(frame)) => Some((Ok::<_, io::Error>(frame), state)),
            Ok(None) => None,
            Err(e) => Some((Err(e), state)),
        }
    });
    (initial.status, initial.headers, Body::from_stream(chunks)).into_response()
}

struct Live {
    app: Arc<SingleFeatureApp>,
    headers: HeaderMap,
    cursor: Option<String>,
    rx: broadcast::Receiver<()>,
    first: Option<String>,
    _permit: tokio::sync::OwnedSemaphorePermit,
}
impl Live {
    async fn next_frame(&mut self) -> io::Result<Option<String>> {
        if let Some(first) = self.first.take() {
            return Ok(Some(if first.is_empty() {
                ": connected\n\n".into()
            } else {
                first
            }));
        }
        let Ok(principal) = self.app.auth.authenticate_headers(&self.headers).await else {
            return Ok(None);
        };
        if self.app.check_access(&principal, false).is_err() {
            return Ok(None);
        }
        let Ok((partition, _)) = self.app.storage_partition(&principal) else {
            return Ok(None);
        };
        // Even a lagged receiver catches up in order, including events committed by another process.
        let events = self
            .app
            .repo
            .events_after(&partition, Some(self.cursor.as_deref().unwrap_or("")))
            .await
            .map_err(|_| io::Error::other("event replay unavailable"))?;
        if let Some(last) = events.last() {
            self.cursor = Some(last.id.clone());
            return Ok(Some(events.iter().map(|e| e.to_sse_frame()).collect()));
        }
        match tokio::time::timeout(Duration::from_secs(3), self.rx.recv()).await {
            Ok(Err(broadcast::error::RecvError::Closed)) => Ok(None),
            _ => Ok(Some(": keep-alive\n\n".into())),
        }
    }
}

mod runtime;
pub use runtime::{compose, run, Registration};
