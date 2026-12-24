pub use meet_feature_common as resilience;
pub mod feature;

use meet_auth_guard::{MeetAuthGuard, SigningSecret};
use meet_feature_common::{FeatureSpec, SingleFeatureApp, SingleFeatureRepository};
use serde_json::Value;
use sqlx::SqlitePool;
use std::sync::Arc;

pub const FEATURE_SPEC: FeatureSpec = FeatureSpec {
    code: "R10-F31",
    table_name: "meet_deployment_release_meta_f31",
    event_type: "com.sonora.r10.air_gapped_sovereign_docker_helm_bundle.v1",
    primary_route: "/api/v2/meet/air-gapped-sovereign-docker-helm-bundle",
    alias_route: "/api/v2/meet/r10-f31",
    prefix: "meet_r10_f31",
};

pub const MIGRATION_SQL: &str = include_str!("../migrations/0001_r10_f31.sql");

pub fn evaluate(
    payload: &Value,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<(Value, String), String> {
    let input: feature::F31Input = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid R10-F31 payload: {e}"))?;
    let out = feature::evaluate_f31_sovereign_bundle(&input,
                    tenant_id,
                    signing_secret,
                    degraded,)?;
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
