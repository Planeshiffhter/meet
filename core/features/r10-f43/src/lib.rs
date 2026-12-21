pub use meet_feature_common as resilience;
pub mod feature;

use meet_auth_guard::{MeetAuthGuard, SigningSecret};
use meet_feature_common::{FeatureSpec, SingleFeatureApp, SingleFeatureRepository};
use serde_json::Value;
use sqlx::SqlitePool;
use std::sync::Arc;

pub const FEATURE_SPEC: FeatureSpec = FeatureSpec {
    code: "R10-F43",
    table_name: "meet_semantic_turn_vad_f43",
    event_type: "com.sonora.r10.sub_80ms_semantic_turn_completion_vad.v1",
    primary_route: "/api/v2/meet/sub-80ms-semantic-turn-completion-vad",
    alias_route: "/api/v2/meet/r10-f43",
    prefix: "meet_r10_f43",
};

pub const MIGRATION_SQL: &str = include_str!("../migrations/0001_r10_f43.sql");

pub fn evaluate(
    payload: &Value,
    _tenant_id: &str,
    _signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<(Value, String), String> {
    let input: feature::F43Input = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid R10-F43 payload: {e}"))?;
    let out = feature::evaluate_f43_semantic_turn_vad(&input, degraded)?;
    let checksum = out.state_checksum.clone();
    let val = serde_json::to_value(out).map_err(|e| e.to_string())?;
    Ok((val, checksum))
}

pub async fn build_app(
    pool: SqlitePool,
    signing_secret: SigningSecret,
    rate_limit_capacity: f64,
    rate_limit_refill_per_sec: f64,
) -> Result<SingleFeatureApp, String> {
    let auth = Arc::new(
        MeetAuthGuard::new(pool.clone(), signing_secret.clone())
            .await
            .map_err(|e| e.to_string())?,
    );
    let repo = Arc::new(
        SingleFeatureRepository::new(pool, FEATURE_SPEC, MIGRATION_SQL)
            .await
            .map_err(|e| e.to_string())?,
    );
    Ok(SingleFeatureApp::new(
        auth,
        repo,
        signing_secret,
        rate_limit_capacity,
        rate_limit_refill_per_sec,
        evaluate,
    ))
}
