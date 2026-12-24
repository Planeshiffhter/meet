pub use meet_feature_common as resilience;
pub mod feature;

use meet_auth_guard::{MeetAuthGuard, SigningSecret};
use meet_feature_common::{FeatureSpec, SingleFeatureApp, SingleFeatureRepository};
use serde_json::Value;
use sqlx::SqlitePool;
use std::sync::Arc;

pub const FEATURE_SPEC: FeatureSpec = FeatureSpec {
    code: "R10-F04",
    table_name: "meet_core_f04_state_f04",
    event_type: "com.sonora.r10.embedded_meetily_audio_core_crate.v1",
    primary_route: "/api/v2/meet/embedded-meetily-audio-core-crate",
    alias_route: "/api/v2/meet/r10-f04",
    prefix: "meet_r10_f04",
};

pub const MIGRATION_SQL: &str = include_str!("../migrations/0001_r10_f04.sql");

pub fn evaluate(
    payload: &Value,
    _tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<(Value, String), String> {
    let input: feature::F04Input = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid R10-F04 payload: {e}"))?;
    let out = feature::extract_f04_grounded(&input, signing_secret, degraded)?;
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
