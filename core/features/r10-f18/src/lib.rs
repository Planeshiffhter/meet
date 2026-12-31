pub use meet_feature_common as resilience;
pub mod feature;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use meet_auth_guard::{MeetAuthGuard, SigningSecret};
use meet_feature_common::{FeatureSpec, SingleFeatureApp, SingleFeatureRepository};
use serde_json::Value;
use sqlx::SqlitePool;
use std::sync::Arc;

pub const FEATURE_SPEC: FeatureSpec = FeatureSpec {
    code: "R10-F18",
    table_name: "meet_security_audit_ledger_f18",
    event_type: "com.sonora.r10.r08_zero_knowledge_e2ee_sensitive_vault_mode.v1",
    primary_route: "/api/v2/meet/r08-zero-knowledge-e2ee-sensitive-vault-mode",
    alias_route: "/api/v2/meet/r10-f18",
    prefix: "meet_r10_f18",
};

pub const MIGRATION_SQL: &str = include_str!("../migrations/0001_r10_f18.sql");

/// Only a client-sealed envelope may cross the persistence boundary. Authentication
/// of the GCM tag belongs to the client that holds the room key.
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct SealedVault {
    vault_scope: String,
    client_key_commitment_sha256: String,
    sealed_envelope_aes256_gcm: String,
}

pub fn evaluate(
    payload: &Value,
    tenant_id: &str,
    _signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<(Value, String), String> {
    if degraded {
        return Err("vault is read-only".into());
    }
    let invalid = || "a client-sealed vault envelope is required".to_owned();
    let input: SealedVault = serde_json::from_value(payload.clone()).map_err(|_| invalid())?;
    if input.vault_scope.is_empty()
        || input.vault_scope.len() > 128
        || !input
            .vault_scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
        || input.client_key_commitment_sha256.len() != 64
        || !input
            .client_key_commitment_sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
        || input.sealed_envelope_aes256_gcm.len() > 90_000
    {
        return Err(invalid());
    }
    let envelope = URL_SAFE_NO_PAD
        .decode(&input.sealed_envelope_aes256_gcm)
        .map_err(|_| invalid())?;
    // 96-bit IV, 1..=65536 bytes of ciphertext and 128-bit authentication tag.
    if !(29..=65564).contains(&envelope.len()) {
        return Err(invalid());
    }
    let canonical =
        serde_json::to_vec(&(FEATURE_SPEC.code, tenant_id, &input)).map_err(|_| invalid())?;
    let checksum = meet_feature_common::sha256_hex(&canonical);
    Ok((
        serde_json::to_value(input).map_err(|_| invalid())?,
        checksum,
    ))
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
    .scoped(false))
}
