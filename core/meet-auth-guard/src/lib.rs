pub mod directory;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use http::{HeaderMap, HeaderValue, StatusCode};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

const SESSION_PREFIX: &str = "meet_sess_v1";
const MIN_SECRET_LEN: usize = 32;
const FORBIDDEN_SECRET_PATTERNS: &[&str] = &[
    "changeme",
    "secret",
    "default",
    "placeholder",
    "test-only-insecure",
    "dev-secret",
    "password",
];

/// Verified server-side security principal resolved exclusively from DB-backed API keys
/// or HMAC-SHA256 signed session tokens. Never populated from raw spoofable headers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VerifiedPrincipal {
    pub tenant_id: String,
    pub actor_id: String,
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    pub auth_method: AuthMethod,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    ApiKey,
    SignedSession,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionClaims {
    tid: String,
    sub: String,
    roles: Vec<String>,
    perms: Vec<String>,
    iat: i64,
    exp: i64,
    jti: String,
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("missing or invalid signing secret configuration: {0}")]
    InvalidSecretConfig(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("cryptographic error: {0}")]
    Crypto(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

impl AuthError {
    pub fn status_code(&self) -> StatusCode {
        match self {
            AuthError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
            AuthError::InvalidSecretConfig(_) | AuthError::Crypto(_) | AuthError::Database(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }

    pub fn security_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        );
        headers.insert(
            http::header::HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        );
        headers
    }
}

/// Validated runtime cryptographic secret loaded from environment (`MEET_SIGNING_SECRET`).
#[derive(Clone)]
pub struct SigningSecret {
    bytes: Vec<u8>,
}

impl SigningSecret {
    pub fn from_env(var_name: &str) -> Result<Self, AuthError> {
        let raw = std::env::var(var_name).map_err(|_| {
            AuthError::InvalidSecretConfig(format!("environment variable {var_name} must be set"))
        })?;
        Self::new(raw)
    }

    pub fn new(raw: impl AsRef<str>) -> Result<Self, AuthError> {
        let trimmed = raw.as_ref().trim();
        if trimmed.len() < MIN_SECRET_LEN {
            return Err(AuthError::InvalidSecretConfig(format!(
                "signing secret must be at least {MIN_SECRET_LEN} bytes"
            )));
        }
        let lower = trimmed.to_ascii_lowercase();
        for forbidden in FORBIDDEN_SECRET_PATTERNS {
            if lower == *forbidden || lower.starts_with(&format!("{forbidden}-")) {
                return Err(AuthError::InvalidSecretConfig(
                    "signing secret uses a forbidden placeholder value".to_string(),
                ));
            }
        }
        Ok(Self {
            bytes: trimmed.as_bytes().to_vec(),
        })
    }

    /// Derive a 32-byte AES-256-GCM key via domain-separated SHA-256.
    pub fn derive_aes256_key(&self, domain: &str) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(domain.as_bytes());
        hasher.update(b":");
        hasher.update(&self.bytes);
        let digest = hasher.finalize();
        let mut out = [0u8; 32];
        out.copy_from_slice(&digest);
        out
    }

    /// Public key identifier, never used as key material.
    pub fn kid(&self) -> String {
        sha256_hex(&self.bytes)[..24].to_owned()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Compute lowercase hex SHA-256 digest.
pub fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hex::encode(hasher.finalize())
}

/// Constant-time HMAC-SHA256 verification.
pub fn verify_hmac_sha256(secret: &[u8], payload: &[u8], expected_tag: &[u8]) -> bool {
    let Ok(mut mac) = HmacSha256::new_from_slice(secret) else {
        return false;
    };
    mac.update(payload);
    let computed = mac.finalize().into_bytes();
    computed.as_slice().ct_eq(expected_tag).into()
}

/// Real AES-256-GCM encryption returning `nonce(12 bytes) || ciphertext+tag` encoded as base64url.
pub fn encrypt_aes256_gcm(
    secret: &SigningSecret,
    domain: &str,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<String, AuthError> {
    let key_bytes = secret.derive_aes256_key(domain);
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| AuthError::Crypto("failed to initialize AES-256-GCM key".into()))?;
    let key = LessSafeKey::new(unbound);

    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| AuthError::Crypto("CSPRNG failure generating nonce".into()))?;

    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::from(aad),
        &mut in_out,
    )
    .map_err(|_| AuthError::Crypto("AES-256-GCM seal failed".into()))?;

    let mut combined = Vec::with_capacity(12 + in_out.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&in_out);
    Ok(URL_SAFE_NO_PAD.encode(combined))
}

/// Real AES-256-GCM decryption for payloads produced by `encrypt_aes256_gcm`.
pub fn decrypt_aes256_gcm(
    secret: &SigningSecret,
    domain: &str,
    aad: &[u8],
    encoded: &str,
) -> Result<Vec<u8>, AuthError> {
    let raw = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| AuthError::Crypto("invalid base64url ciphertext".into()))?;
    if raw.len() < 12 + 16 {
        return Err(AuthError::Crypto("ciphertext truncated".into()));
    }
    let (nonce_slice, cipher_slice) = raw.split_at(12);
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(nonce_slice);

    let key_bytes = secret.derive_aes256_key(domain);
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| AuthError::Crypto("failed to initialize AES-256-GCM key".into()))?;
    let key = LessSafeKey::new(unbound);

    let mut buf = cipher_slice.to_vec();
    let plaintext = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(aad),
            &mut buf,
        )
        .map_err(|_| AuthError::Crypto("AES-256-GCM authentication tag mismatch".into()))?;
    Ok(plaintext.to_vec())
}

/// Fail-closed SQLite-backed Auth, Tenant Isolation & RBAC Guard.
#[derive(Clone)]
pub struct MeetAuthGuard {
    pool: SqlitePool,
    signing_secret: SigningSecret,
    previous: Option<SigningSecret>,
}

#[derive(Clone)]
pub struct IssuedApiKey {
    pub id: String,
    pub raw_key: String,
    pub key_prefix: String,
    pub key_hash: String,
}

impl MeetAuthGuard {
    pub async fn new(pool: SqlitePool, signing_secret: SigningSecret) -> Result<Self, AuthError> {
        let guard = Self {
            pool,
            signing_secret,
            previous: None,
        };
        guard.run_migrations().await?;
        Ok(guard)
    }

    /// Keep the previous verification key only during the operator-defined rollover window.
    pub fn with_previous(mut self, key: SigningSecret) -> Result<Self, AuthError> {
        if self.signing_secret.kid() == key.kid() {
            return Err(AuthError::InvalidSecretConfig(
                "rotation requires distinct keys".into(),
            ));
        }
        self.previous = Some(key);
        Ok(self)
    }

    pub async fn run_migrations(&self) -> Result<(), AuthError> {
        let migration_sql = include_str!("../migrations/0001_meet_auth_guard.sql");
        for stmt in migration_sql.split(';') {
            let trimmed = stmt.trim();
            if !trimmed.is_empty() {
                sqlx::query(trimmed).execute(&self.pool).await?;
            }
        }
        Ok(())
    }

    /// Disable an identity within the authenticated operator's workspace. The
    /// grant is narrower than either generic administrator or feature write.
    pub async fn deprovision_actor(
        &self,
        headers: &HeaderMap,
        subject: &str,
    ) -> Result<(), AuthError> {
        let operator = self.authenticate_headers(headers).await?;
        let grant = "R10-F27:scim:deprovision";
        if !operator.permissions.iter().any(|p| p == grant)
            || subject.trim().is_empty()
            || subject != subject.trim()
            || subject == operator.actor_id
        {
            return Err(AuthError::Forbidden(
                "SCIM operator grant and a distinct subject are required".into(),
            ));
        }
        self.authorize(&operator, &operator.tenant_id, grant)?;
        let now = Utc::now().to_rfc3339();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let inserted = sqlx::query("INSERT INTO meet_auth_disabled_actors (tenant_id,actor_id,disabled_at) VALUES (?,?,?) ON CONFLICT(tenant_id,actor_id) DO NOTHING")
            .bind(&operator.tenant_id).bind(subject).bind(&now).execute(&mut *tx).await?;
        sqlx::query("UPDATE meet_auth_api_keys SET revoked_at=? WHERE tenant_id=? AND actor_id=? AND revoked_at IS NULL")
            .bind(&now).bind(&operator.tenant_id).bind(subject).execute(&mut *tx).await?;
        if inserted.rows_affected() != 0 {
            sqlx::query("INSERT INTO meet_auth_audit_events (id,tenant_id,actor_id,action,outcome,reason,created_at) VALUES (?,?,?,'SCIM_DEPROVISION','DISABLED',?,?)")
                .bind(Uuid::new_v4().to_string()).bind(&operator.tenant_id).bind(&operator.actor_id)
                .bind(subject).bind(&now).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn require_active(&self, tenant: &str, subject: &str) -> Result<(), AuthError> {
        let disabled: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM meet_auth_disabled_actors WHERE tenant_id=? AND actor_id=?)")
            .bind(tenant).bind(subject).fetch_one(&self.pool).await?;
        if disabled {
            return Err(AuthError::Unauthorized("identity is disabled".into()));
        }
        Ok(())
    }

    /// Issue and persist a new SHA-256 hashed API key in SQLite.
    pub async fn issue_api_key(
        &self,
        tenant_id: &str,
        actor_id: &str,
        roles: &[&str],
        permissions: &[&str],
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<IssuedApiKey, AuthError> {
        if tenant_id.trim().is_empty() || actor_id.trim().is_empty() {
            return Err(AuthError::Unauthorized(
                "tenant_id and actor_id are required".into(),
            ));
        }
        let rng = SystemRandom::new();
        self.require_active(tenant_id, actor_id).await?;
        let mut entropy = [0u8; 24];
        rng.fill(&mut entropy)
            .map_err(|_| AuthError::Crypto("CSPRNG failure generating API key".into()))?;
        let raw_key = format!("mk_live_{}", hex::encode(entropy));
        let key_prefix = raw_key[..14].to_string();
        let key_hash = sha256_hex(raw_key.as_bytes());
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let roles_json =
            serde_json::to_string(roles).map_err(|e| AuthError::Crypto(e.to_string()))?;
        let permissions_json =
            serde_json::to_string(permissions).map_err(|e| AuthError::Crypto(e.to_string()))?;

        sqlx::query(
            "INSERT INTO meet_auth_api_keys
             (id, tenant_id, actor_id, key_prefix, key_hash, roles_json, permissions_json, created_at, expires_at, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL)",
        )
        .bind(&id)
        .bind(tenant_id)
        .bind(actor_id)
        .bind(&key_prefix)
        .bind(&key_hash)
        .bind(&roles_json)
        .bind(&permissions_json)
        .bind(&now)
        .bind(expires_at.map(|d| d.to_rfc3339()))
        .execute(&self.pool)
        .await?;

        Ok(IssuedApiKey {
            id,
            raw_key,
            key_prefix,
            key_hash,
        })
    }

    pub async fn revoke_api_key(&self, key_id: &str) -> Result<(), AuthError> {
        let now = Utc::now().to_rfc3339();
        let updated = sqlx::query(
            "UPDATE meet_auth_api_keys SET revoked_at = COALESCE(revoked_at, ?1) WHERE id = ?2",
        )
        .bind(&now)
        .bind(key_id)
        .execute(&self.pool)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(AuthError::Database(sqlx::Error::RowNotFound));
        }
        Ok(())
    }

    /// Issue a signed HMAC-SHA256 session token bound to tenant, actor, roles, and permissions.
    pub fn issue_session_token(
        &self,
        tenant_id: &str,
        actor_id: &str,
        roles: &[&str],
        permissions: &[&str],
        ttl: Duration,
    ) -> Result<String, AuthError> {
        let now = Utc::now();
        let claims = SessionClaims {
            tid: tenant_id.to_string(),
            sub: actor_id.to_string(),
            roles: roles.iter().map(|r| (*r).to_string()).collect(),
            perms: permissions.iter().map(|p| (*p).to_string()).collect(),
            iat: now.timestamp(),
            exp: (now + ttl).timestamp(),
            jti: Uuid::new_v4().to_string(),
        };
        let payload_json =
            serde_json::to_vec(&claims).map_err(|e| AuthError::Crypto(e.to_string()))?;
        let payload_b64 = URL_SAFE_NO_PAD.encode(&payload_json);
        let signing_input = format!(
            "{SESSION_PREFIX}.{}.{payload_b64}",
            self.signing_secret.kid()
        );

        let mut mac = HmacSha256::new_from_slice(self.signing_secret.as_bytes())
            .map_err(|_| AuthError::Crypto("invalid HMAC key".into()))?;
        mac.update(signing_input.as_bytes());
        let tag = mac.finalize().into_bytes();
        let tag_b64 = URL_SAFE_NO_PAD.encode(tag);

        Ok(format!("{signing_input}.{tag_b64}"))
    }

    /// Authenticate strictly from `Authorization: Bearer <session_token>` or `X-API-Key: <raw_key>`.
    /// Never trusts raw identity/role headers.
    pub async fn authenticate_headers(
        &self,
        headers: &HeaderMap,
    ) -> Result<VerifiedPrincipal, AuthError> {
        if headers.get_all(http::header::AUTHORIZATION).iter().count()
            + headers.get_all("x-api-key").iter().count()
            > 1
        {
            return Err(AuthError::Unauthorized("ambiguous credentials".into()));
        }
        if let Some(auth_val) = headers.get(http::header::AUTHORIZATION) {
            let auth_str = auth_val
                .to_str()
                .map_err(|_| AuthError::Unauthorized("malformed Authorization header".into()))?;
            if let Some(token) = auth_str.strip_prefix("Bearer ") {
                let token = token.trim();
                if token.starts_with(SESSION_PREFIX) {
                    let principal = self.verify_session_token(token)?;
                    self.require_active(&principal.tenant_id, &principal.actor_id)
                        .await?;
                    return Ok(principal);
                }
                if token.starts_with("mk_live_") {
                    return self.verify_api_key(token).await;
                }
                return Err(AuthError::Unauthorized(
                    "unsupported bearer credential format".into(),
                ));
            }
            return Err(AuthError::Unauthorized(
                "Authorization header must use Bearer scheme".into(),
            ));
        }

        if let Some(api_key_val) = headers.get("x-api-key") {
            let raw_key = api_key_val
                .to_str()
                .map_err(|_| AuthError::Unauthorized("malformed x-api-key header".into()))?
                .trim();
            return self.verify_api_key(raw_key).await;
        }

        Err(AuthError::Unauthorized(
            "missing verified Authorization Bearer token or x-api-key credential".into(),
        ))
    }

    async fn verify_api_key(&self, raw_key: &str) -> Result<VerifiedPrincipal, AuthError> {
        if raw_key.is_empty() {
            return Err(AuthError::Unauthorized("empty API key".into()));
        }
        let lookup_hash = sha256_hex(raw_key.as_bytes());
        let row = sqlx::query(
            "SELECT tenant_id, actor_id, roles_json, permissions_json, expires_at, revoked_at
             FROM meet_auth_api_keys
             WHERE key_hash = ?1",
        )
        .bind(&lookup_hash)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Err(AuthError::Unauthorized("invalid API key".into()));
        };

        let revoked_at: Option<String> = row.try_get("revoked_at")?;
        if revoked_at.is_some() {
            return Err(AuthError::Unauthorized("API key has been revoked".into()));
        }

        let expires_at: Option<String> = row.try_get("expires_at")?;
        if let Some(exp_str) = expires_at {
            let exp_dt = DateTime::parse_from_rfc3339(&exp_str)
                .map_err(|_| AuthError::Unauthorized("corrupted key expiration".into()))?
                .with_timezone(&Utc);
            if Utc::now() >= exp_dt {
                return Err(AuthError::Unauthorized("API key has expired".into()));
            }
        }

        let tenant_id: String = row.try_get("tenant_id")?;
        let actor_id: String = row.try_get("actor_id")?;
        self.require_active(&tenant_id, &actor_id).await?;
        let roles_json: String = row.try_get("roles_json")?;
        let perms_json: String = row.try_get("permissions_json")?;
        let roles: Vec<String> = serde_json::from_str(&roles_json)
            .map_err(|_| AuthError::Unauthorized("corrupted roles payload".into()))?;
        let permissions: Vec<String> = serde_json::from_str(&perms_json)
            .map_err(|_| AuthError::Unauthorized("corrupted permissions payload".into()))?;

        let permissions = if roles == ["directory-member"] {
            self.directory_access(&tenant_id, &actor_id, &permissions)
                .await?
        } else {
            permissions
        };

        if roles.is_empty() {
            return Err(AuthError::Forbidden(
                "authenticated principal has no assigned roles".into(),
            ));
        }

        Ok(VerifiedPrincipal {
            tenant_id,
            actor_id,
            roles,
            permissions,
            auth_method: AuthMethod::ApiKey,
        })
    }

    fn verify_session_token(&self, token: &str) -> Result<VerifiedPrincipal, AuthError> {
        if token.len() > 8192 {
            return Err(AuthError::Unauthorized("oversize session".into()));
        }
        let parts: Vec<_> = token.split('.').collect();
        let (payload, tag, secret) = match parts.as_slice() {
            [SESSION_PREFIX, kid, payload, tag] => {
                let secret = std::iter::once(&self.signing_secret)
                    .chain(self.previous.iter())
                    .find(|key| key.kid() == *kid)
                    .ok_or_else(|| AuthError::Unauthorized("unknown signing key".into()))?;
                (*payload, *tag, secret)
            }
            // Pre-rotation v1 tokens are accepted only against the current key.
            [SESSION_PREFIX, payload, tag] => (*payload, *tag, &self.signing_secret),
            _ => {
                return Err(AuthError::Unauthorized(
                    "invalid session token structure".into(),
                ))
            }
        };
        let provided_tag = URL_SAFE_NO_PAD
            .decode(tag)
            .map_err(|_| AuthError::Unauthorized("invalid session signature encoding".into()))?;
        let signing_input = &token[..token.len() - tag.len() - 1];
        if !verify_hmac_sha256(secret.as_bytes(), signing_input.as_bytes(), &provided_tag) {
            return Err(AuthError::Unauthorized("session signature mismatch".into()));
        }
        let payload_bytes = URL_SAFE_NO_PAD
            .decode(payload)
            .map_err(|_| AuthError::Unauthorized("invalid session payload encoding".into()))?;
        let claims: SessionClaims = serde_json::from_slice(&payload_bytes)
            .map_err(|_| AuthError::Unauthorized("invalid session claims JSON".into()))?;

        if Utc::now().timestamp() >= claims.exp
            || claims.iat > Utc::now().timestamp()
            || claims.exp <= claims.iat
        {
            return Err(AuthError::Unauthorized("session token has expired".into()));
        }
        if claims.tid.trim().is_empty() || claims.sub.trim().is_empty() {
            return Err(AuthError::Unauthorized(
                "session claims missing tenant or subject".into(),
            ));
        }
        if claims.roles.is_empty() {
            return Err(AuthError::Forbidden(
                "authenticated session has no assigned roles".into(),
            ));
        }

        Ok(VerifiedPrincipal {
            tenant_id: claims.tid,
            actor_id: claims.sub,
            roles: claims.roles,
            permissions: claims.perms,
            auth_method: AuthMethod::SignedSession,
        })
    }

    /// Enforce tenant isolation & RBAC permission check (fail-closed -> 403 Forbidden).
    pub fn authorize(
        &self,
        principal: &VerifiedPrincipal,
        target_tenant_id: &str,
        required_permission: &str,
    ) -> Result<(), AuthError> {
        if principal.tenant_id != target_tenant_id {
            return Err(AuthError::Forbidden("cross-tenant access denied".into()));
        }
        if principal.roles.is_empty() {
            return Err(AuthError::Forbidden("principal has no active roles".into()));
        }
        let is_admin = principal.roles.iter().any(|r| r == "admin" || r == "owner");
        let has_perm = principal
            .permissions
            .iter()
            .any(|p| p == required_permission || p == "*");
        if !is_admin && !has_perm {
            return Err(AuthError::Forbidden(format!(
                "missing required permission: {required_permission}"
            )));
        }
        Ok(())
    }

    pub async fn record_audit(
        &self,
        tenant_id: &str,
        actor_id: &str,
        action: &str,
        outcome: &str,
        reason: Option<&str>,
    ) -> Result<(), AuthError> {
        sqlx::query(
            "INSERT INTO meet_auth_audit_events (id, tenant_id, actor_id, action, outcome, reason, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(tenant_id)
        .bind(actor_id)
        .bind(action)
        .bind(outcome)
        .bind(reason)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_guard() -> MeetAuthGuard {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("sqlite memory pool");
        let secret = SigningSecret::new("k9f2a8b4c7d1e3f5a0b2c4d6e8f0a1b3c5d7e9f1a3b5c7d9")
            .expect("valid secret");
        MeetAuthGuard::new(pool, secret).await.expect("guard init")
    }

    #[tokio::test]
    async fn rejects_weak_or_placeholder_signing_secret() {
        assert!(SigningSecret::new("short").is_err());
        assert!(SigningSecret::new("secret-0000000000000000000000000000000").is_err());
        assert!(SigningSecret::new("placeholder-12345678901234567890123456").is_err());
    }

    #[tokio::test]
    async fn api_key_auth_succeeds_and_revocation_fails_closed() {
        let guard = setup_guard().await;
        let issued = guard
            .issue_api_key("tenant-alpha", "user-1", &["member"], &["meet:write"], None)
            .await
            .expect("issue key");

        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_str(&issued.raw_key).unwrap());

        let principal = guard
            .authenticate_headers(&headers)
            .await
            .expect("valid key");
        assert_eq!(principal.tenant_id, "tenant-alpha");
        assert_eq!(principal.actor_id, "user-1");
        assert_eq!(principal.auth_method, AuthMethod::ApiKey);
        assert!(guard
            .authorize(&principal, "tenant-alpha", "meet:write")
            .is_ok());

        // Cross-tenant denied -> 403
        let err = guard
            .authorize(&principal, "tenant-beta", "meet:write")
            .expect_err("cross-tenant must fail");
        assert_eq!(err.status_code(), StatusCode::FORBIDDEN);

        // Missing permission denied -> 403
        let err = guard
            .authorize(&principal, "tenant-alpha", "meet:admin")
            .expect_err("missing permission must fail");
        assert_eq!(err.status_code(), StatusCode::FORBIDDEN);

        // Revoked key denied -> 401
        guard.revoke_api_key(&issued.id).await.expect("revoke");
        let err = guard
            .authenticate_headers(&headers)
            .await
            .expect_err("revoked key must fail");
        assert_eq!(err.status_code(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn rejects_unauthenticated_requests_and_spoofed_identity_headers() {
        let guard = setup_guard().await;
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::HeaderName::from_static("x-forwarded-user"),
            HeaderValue::from_static("spoofed-admin"),
        );

        let err = guard
            .authenticate_headers(&headers)
            .await
            .expect_err("spoofed header without credential must fail");
        assert_eq!(err.status_code(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn signed_session_token_verifies_and_rejects_tampering_or_expiry() {
        let guard = setup_guard().await;
        let token = guard
            .issue_session_token(
                "tenant-alpha",
                "user-2",
                &["operator"],
                &["meet:read", "meet:write"],
                Duration::minutes(15),
            )
            .expect("issue token");

        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
        );
        let principal = guard
            .authenticate_headers(&headers)
            .await
            .expect("valid session");
        assert_eq!(principal.tenant_id, "tenant-alpha");
        assert_eq!(principal.auth_method, AuthMethod::SignedSession);

        // Tamper signature -> 401
        let tampered = format!("{token}A");
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {tampered}")).unwrap(),
        );
        let err = guard
            .authenticate_headers(&headers)
            .await
            .expect_err("tampered");
        assert_eq!(err.status_code(), StatusCode::UNAUTHORIZED);

        // Expired token -> 401
        let expired = guard
            .issue_session_token(
                "tenant-alpha",
                "user-2",
                &["operator"],
                &["meet:read"],
                Duration::seconds(-10),
            )
            .expect("expired token");
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {expired}")).unwrap(),
        );
        let err = guard
            .authenticate_headers(&headers)
            .await
            .expect_err("expired");
        assert_eq!(err.status_code(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn aes256_gcm_roundtrip_and_aad_integrity() {
        let secret = SigningSecret::new("k9f2a8b4c7d1e3f5a0b2c4d6e8f0a1b3c5d7e9f1a3b5c7d9")
            .expect("valid secret");
        let ct = encrypt_aes256_gcm(
            &secret,
            "meet.vault.v1",
            b"tenant-alpha",
            b"sensitive transcript",
        )
        .expect("encrypt");
        let pt =
            decrypt_aes256_gcm(&secret, "meet.vault.v1", b"tenant-alpha", &ct).expect("decrypt");
        assert_eq!(pt, b"sensitive transcript");

        // Wrong AAD must fail authentication tag check
        assert!(decrypt_aes256_gcm(&secret, "meet.vault.v1", b"tenant-beta", &ct).is_err());
    }

    #[tokio::test]
    async fn rollover_accepts_previous_until_retired_and_rejects_ambiguous_headers() {
        let old = setup_guard().await;
        let token = old
            .issue_session_token(
                "org",
                "member",
                &["viewer"],
                &["meet:read"],
                Duration::minutes(1),
            )
            .unwrap();
        let key = SigningSecret::new(Uuid::new_v4().to_string()).unwrap();
        let new = MeetAuthGuard::new(old.pool.clone(), key.clone())
            .await
            .unwrap();
        let both = new
            .clone()
            .with_previous(old.signing_secret.clone())
            .unwrap();
        assert!(new.clone().with_previous(key.clone()).is_err());
        assert!(new.verify_session_token(&token).is_err());
        assert_eq!(
            both.verify_session_token(&token).unwrap().actor_id,
            "member"
        );
        assert!(both
            .verify_session_token(&token.replace(&old.signing_secret.kid(), &key.kid()))
            .is_err());
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
        );
        headers.append("x-api-key", HeaderValue::from_static("second"));
        assert_eq!(
            both.authenticate_headers(&headers)
                .await
                .unwrap_err()
                .status_code(),
            StatusCode::UNAUTHORIZED
        );
    }
}
