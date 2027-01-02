//! Scoped SCIM 2.0 deactivation and group membership endpoints. Never accept an arbitrary identity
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
    if let Err(status) = check_headers(&headers) {
        return failure(status);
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

fn check_headers(headers: &HeaderMap) -> Result<(), StatusCode> {
    let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    if !token.starts_with("Bearer mk_live_")
        || headers.contains_key("x-api-key")
        || headers.get_all(header::AUTHORIZATION).iter().count() != 1
    {
        return Err(StatusCode::UNAUTHORIZED);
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
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MembersPatch {
    schemas: [String; 1],
    #[serde(rename = "Operations")]
    operations: [Members; 1],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Members {
    op: String,
    path: String,
    value: Vec<Member>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    value: String,
}

async fn sync_members(
    State(auth): State<Arc<MeetAuthGuard>>,
    Path(group): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(status) = check_headers(&headers) {
        return failure(status);
    }
    let Some(version) = headers
        .get(header::IF_MATCH)
        .and_then(|x| x.to_str().ok())
        .and_then(|v| v.strip_prefix('"'))
        .and_then(|v| v.strip_suffix('"'))
        .and_then(|s| s.parse::<i64>().ok())
    else {
        return failure(StatusCode::PRECONDITION_REQUIRED);
    };
    let Ok(MembersPatch {
        schemas: [schema],
        operations: [op],
    }) = serde_json::from_slice(&body)
    else {
        return failure(StatusCode::BAD_REQUEST);
    };
    if schema != "urn:ietf:params:scim:api:messages:2.0:PatchOp"
        || !op.op.eq_ignore_ascii_case("replace")
        || !op.path.eq_ignore_ascii_case("members")
        || headers.get_all(header::IF_MATCH).iter().count() != 1
    {
        return failure(StatusCode::BAD_REQUEST);
    }
    let members: Vec<_> = op.value.into_iter().map(|m| m.value).collect();
    match auth
        .replace_scim_members(&headers, &group, version, &members)
        .await
    {
        Ok(Some(next)) => (
            StatusCode::NO_CONTENT,
            [
                (header::ETAG, format!(r#""{next}""#)),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
        )
            .into_response(),
        Ok(None) => failure(StatusCode::PRECONDITION_FAILED),
        Err(error) => failure(error.status_code()),
    }
}

pub fn router(auth: Arc<MeetAuthGuard>) -> Router {
    Router::new()
        .route("/scim/v2/Users/{subject}", patch(deactivate))
        .route("/scim/v2/Groups/{group}", patch(sync_members))
        .layer(DefaultBodyLimit::max(8192))
        .with_state(auth)
}
