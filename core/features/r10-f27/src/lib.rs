pub mod scim;
pub use meet_feature_common as resilience;
pub mod feature;

use meet_auth_guard::{MeetAuthGuard, SigningSecret};
use meet_feature_common::{FeatureSpec, SingleFeatureApp, SingleFeatureRepository};
use serde_json::Value;
use sqlx::SqlitePool;
use std::sync::Arc;

pub const FEATURE_SPEC: FeatureSpec = FeatureSpec {
    code: "R10-F27",
    table_name: "meet_enterprise_scim_sync_f27",
    event_type: "com.sonora.r10.sso_saml_oidc_scim_immutable_audit_log.v1",
    primary_route: "/api/v2/meet/sso-saml-oidc-scim-immutable-audit-log",
    alias_route: "/api/v2/meet/r10-f27",
    prefix: "meet_r10_f27",
};

pub const MIGRATION_SQL: &str = include_str!("../migrations/0001_r10_f27.sql");

pub fn evaluate(
    payload: &Value,
    tenant_id: &str,
    _signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<(Value, String), String> {
    let input: feature::F27Input = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid R10-F27 payload: {e}"))?;
    let out = feature::evaluate_f27_sso_scim(&input, tenant_id, degraded)?;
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
    )
    .scoped(true))
}
