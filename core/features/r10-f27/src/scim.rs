//! Narrow SCIM 2.0 deactivation endpoint. Never accept an arbitrary identity
//! assertion, workspace ID, group assignment or reactivation from the body.
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::patch,
    Json, Router,
};
use meet_auth_guard::MeetAuthGuard;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    schemas: [String; 1],
    #[serde(rename = "Operations")]
    operations: [Replace; 1],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replace {
    op: String,
    path: String,
    value: bool,
}

fn failure(status: StatusCode) -> Response {
    (status, [(header::CONTENT_TYPE, "application/scim+json"),(header::CACHE_CONTROL,"no-store")],
        Json(json!({"schemas":["urn:ietf:params:scim:api:messages:2.0:Error"],"status":status.as_u16().to_string()}))).into_response()
}

async fn deactivate(
    State(auth): State<Arc<MeetAuthGuard>>,
    Path(subject): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return failure(StatusCode::UNAUTHORIZED);
    };
    if !token.starts_with("Bearer mk_live_")
        || headers.contains_key("x-api-key")
        || headers.get_all(header::AUTHORIZATION).iter().count() != 1
    {
        return failure(StatusCode::UNAUTHORIZED);
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or("")
        .trim();
    if headers.get_all(header::CONTENT_TYPE).iter().count() != 1
        || !["application/scim+json", "application/json"]
            .iter()
            .any(|t| t.eq_ignore_ascii_case(content_type))
    {
        return failure(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let Ok(Patch {
        schemas: [schema],
        operations: [op],
    }) = serde_json::from_slice(&body)
    else {
        return failure(StatusCode::BAD_REQUEST);
    };
    if schema != "urn:ietf:params:scim:api:messages:2.0:PatchOp"
        || !op.op.eq_ignore_ascii_case("replace")
        || !op.path.eq_ignore_ascii_case("active")
        || op.value
        || subject.len() > 256
        || subject
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        return failure(StatusCode::BAD_REQUEST);
    }
    match auth.deprovision_actor(&headers, &subject).await {
        Ok(()) => (
            StatusCode::NO_CONTENT,
            [(header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
        Err(error) => failure(error.status_code()),
    }
}

pub fn router(auth: Arc<MeetAuthGuard>) -> Router {
    Router::new()
        .route("/scim/v2/Users/{subject}", patch(deactivate))
        .layer(DefaultBodyLimit::max(8192))
        .with_state(auth)
}
