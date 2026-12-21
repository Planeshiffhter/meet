use chrono::{DateTime, Duration, Utc};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use meet_auth_guard::{AuthError, MeetAuthGuard, SigningSecret};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Copy)]
pub struct FeatureSpec {
    pub code: &'static str,
    pub table_name: &'static str,
    pub event_type: &'static str,
    pub primary_route: &'static str,
    pub alias_route: &'static str,
    pub prefix: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudEventEnvelope {
    pub specversion: String,
    pub id: String,
    pub source: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub subject: String,
    pub time: String,
    pub datacontenttype: String,
    pub data: Value,
}

impl CloudEventEnvelope {
    pub fn new(
        feature_code: &str,
        event_type: &str,
        tenant_id: &str,
        record_id: &str,
        data: Value,
    ) -> Self {
        Self {
            specversion: "1.0".to_string(),
            id: Uuid::new_v4().to_string(),
            source: format!("/meet/core/{}", feature_code.to_ascii_lowercase()),
            event_type: event_type.to_string(),
            subject: format!("tenant:{tenant_id}/record:{record_id}"),
            time: Utc::now().to_rfc3339(),
            datacontenttype: "application/json".to_string(),
            data,
        }
    }

    pub fn to_sse_frame(&self) -> String {
        let payload = serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string());
        format!(
            "id: {}\nevent: {}\ndata: {}\n\n",
            self.id, self.event_type, payload
        )
    }
}

pub fn validate_dag_acyclic(edges: &[(String, String)]) -> Result<Vec<String>, String> {
    if edges.is_empty() {
        return Ok(Vec::new());
    }

    let mut nodes: BTreeSet<String> = BTreeSet::new();
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();

    for (from, to) in edges {
        let f = from.trim();
        let t = to.trim();
        if f.is_empty() || t.is_empty() {
            return Err("DAG edge endpoints must be non-empty".to_string());
        }
        if f == t {
            return Err(format!("DAG cycle detected: self-loop on node '{f}'"));
        }
        nodes.insert(f.to_string());
        nodes.insert(t.to_string());
        in_degree.entry(f.to_string()).or_insert(0);
        in_degree.entry(t.to_string()).or_insert(0);
        if adj.entry(f.to_string()).or_default().insert(t.to_string()) {
            *in_degree.entry(t.to_string()).or_insert(0) += 1;
        }
    }

    let mut ready: BTreeSet<String> = in_degree
        .iter()
        .filter_map(|(node, &deg)| if deg == 0 { Some(node.clone()) } else { None })
        .collect();

    let mut order = Vec::with_capacity(nodes.len());
    while let Some(curr) = ready.pop_first() {
        order.push(curr.clone());
        if let Some(neighbors) = adj.get(&curr) {
            for next in neighbors {
                if let Some(deg) = in_degree.get_mut(next) {
                    *deg -= 1;
                    if *deg == 0 {
                        ready.insert(next.clone());
                    }
                }
            }
        }
    }

    if order.len() != nodes.len() {
        return Err("DAG cycle detected in pipeline graph".to_string());
    }
    Ok(order)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub struct TenantCircuitBreaker {
    failure_threshold: usize,
    window_secs: i64,
    cooldown_secs: i64,
    state: Mutex<HashMap<String, BreakerEntry>>,
}

struct BreakerEntry {
    failures: VecDeque<DateTime<Utc>>,
    opened_until: Option<DateTime<Utc>>,
}

impl TenantCircuitBreaker {
    pub fn new(failure_threshold: usize, window_secs: i64, cooldown_secs: i64) -> Self {
        Self {
            failure_threshold,
            window_secs,
            cooldown_secs,
            state: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_open(&self, tenant_id: &str) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = Utc::now();
        if let Some(entry) = guard.get_mut(tenant_id) {
            if let Some(until) = entry.opened_until {
                if now < until {
                    return true;
                }
                entry.opened_until = None;
                entry.failures.clear();
            }
        }
        false
    }

    pub fn record_failure(&self, tenant_id: &str) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = Utc::now();
        let cutoff = now - Duration::seconds(self.window_secs);
        let entry = guard
            .entry(tenant_id.to_string())
            .or_insert_with(|| BreakerEntry {
                failures: VecDeque::new(),
                opened_until: None,
            });
        while let Some(front) = entry.failures.front() {
            if *front < cutoff {
                entry.failures.pop_front();
            } else {
                break;
            }
        }
        entry.failures.push_back(now);
        if entry.failures.len() >= self.failure_threshold {
            entry.opened_until = Some(now + Duration::seconds(self.cooldown_secs));
            return true;
        }
        false
    }

    pub fn record_success(&self, tenant_id: &str) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(tenant_id) {
            entry.failures.clear();
            entry.opened_until = None;
        }
    }
}

pub struct TenantRateLimiter {
    capacity: f64,
    refill_per_sec: f64,
    buckets: Mutex<HashMap<String, Bucket>>,
}

struct Bucket {
    tokens: f64,
    last_refill: DateTime<Utc>,
}

impl TenantRateLimiter {
    pub fn new(capacity: f64, refill_per_sec: f64) -> Self {
        Self {
            capacity,
            refill_per_sec,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn try_acquire(&self, tenant_id: &str) -> bool {
        let mut guard = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let now = Utc::now();
        let bucket = guard
            .entry(tenant_id.to_string())
            .or_insert_with(|| Bucket {
                tokens: self.capacity,
                last_refill: now,
            });
        let elapsed_secs = (now - bucket.last_refill).num_milliseconds().max(0) as f64 / 1000.0;
        bucket.tokens = (bucket.tokens + elapsed_secs * self.refill_per_sec).min(self.capacity);
        bucket.last_refill = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureRecord {
    pub id: String,
    pub feature_code: String,
    pub tenant_id: String,
    pub actor_id: String,
    pub payload: Value,
    pub computed: Value,
    pub state_checksum: String,
    pub version: i64,
    pub degraded_mode: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Error)]
pub enum RepoError {
    #[error("record not found")]
    NotFound,
    #[error("optimistic lock version conflict: expected {expected}, actual {actual}")]
    VersionConflict { expected: i64, actual: i64 },
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

#[derive(Clone)]
pub struct SingleFeatureRepository {
    pool: SqlitePool,
    spec: FeatureSpec,
}

impl SingleFeatureRepository {
    pub async fn new(
        pool: SqlitePool,
        spec: FeatureSpec,
        migration_sql: &str,
    ) -> Result<Self, RepoError> {
        let repo = Self { pool, spec };
        for stmt in migration_sql.split(';') {
            let trimmed = stmt.trim();
            if !trimmed.is_empty() {
                sqlx::query(trimmed).execute(&repo.pool).await?;
            }
        }
        Ok(repo)
    }

    pub fn spec(&self) -> FeatureSpec {
        self.spec
    }

    pub async fn is_tenant_degraded(&self, tenant_id: &str) -> Result<bool, RepoError> {
        let sql = format!(
            "SELECT 1 FROM {}_degraded_tenants WHERE tenant_id = ?1 LIMIT 1",
            self.spec.prefix
        );
        let row = sqlx::query(&sql)
            .bind(tenant_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    pub async fn set_tenant_degraded(
        &self,
        tenant_id: &str,
        degraded: bool,
        reason: &str,
    ) -> Result<(), RepoError> {
        if degraded {
            let sql = format!(
                "INSERT INTO {}_degraded_tenants (tenant_id, reason, activated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(tenant_id) DO UPDATE SET reason = excluded.reason, activated_at = excluded.activated_at",
                self.spec.prefix
            );
            sqlx::query(&sql)
                .bind(tenant_id)
                .bind(reason)
                .bind(Utc::now().to_rfc3339())
                .execute(&self.pool)
                .await?;
        } else {
            let sql = format!(
                "DELETE FROM {}_degraded_tenants WHERE tenant_id = ?1",
                self.spec.prefix
            );
            sqlx::query(&sql)
                .bind(tenant_id)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    pub async fn find_idempotent_response(
        &self,
        tenant_id: &str,
        idem_key: &str,
    ) -> Result<Option<(u16, String)>, RepoError> {
        let sql = format!(
            "SELECT status_code, response_json FROM {}_idempotency_keys
             WHERE tenant_id = ?1 AND feature_code = ?2 AND idempotency_key = ?3",
            self.spec.prefix
        );
        let row = sqlx::query(&sql)
            .bind(tenant_id)
            .bind(self.spec.code)
            .bind(idem_key)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|r| {
            let status: i64 = r.get("status_code");
            let body: String = r.get("response_json");
            (status as u16, body)
        }))
    }

    pub async fn save_idempotent_response(
        &self,
        tenant_id: &str,
        idem_key: &str,
        record_id: &str,
        status_code: u16,
        response_json: &str,
    ) -> Result<(), RepoError> {
        let sql = format!(
            "INSERT OR IGNORE INTO {}_idempotency_keys
             (tenant_id, feature_code, idempotency_key, record_id, status_code, response_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            self.spec.prefix
        );
        sqlx::query(&sql)
            .bind(tenant_id)
            .bind(self.spec.code)
            .bind(idem_key)
            .bind(record_id)
            .bind(i64::from(status_code))
            .bind(response_json)
            .bind(Utc::now().to_rfc3339())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_record(
        &self,
        tenant_id: &str,
        actor_id: &str,
        payload: &Value,
        computed: &Value,
        state_checksum: &str,
        degraded_mode: bool,
    ) -> Result<(FeatureRecord, CloudEventEnvelope), RepoError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let sql = format!(
            "INSERT INTO {} (id, tenant_id, actor_id, payload_json, computed_json, state_checksum, version, degraded_mode, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9)",
            self.spec.table_name
        );
        sqlx::query(&sql)
            .bind(&id)
            .bind(tenant_id)
            .bind(actor_id)
            .bind(serde_json::to_string(payload)?)
            .bind(serde_json::to_string(computed)?)
            .bind(state_checksum)
            .bind(i64::from(degraded_mode))
            .bind(&now)
            .bind(&now)
            .execute(&self.pool)
            .await?;

        let record = FeatureRecord {
            id: id.clone(),
            feature_code: self.spec.code.to_string(),
            tenant_id: tenant_id.to_string(),
            actor_id: actor_id.to_string(),
            payload: payload.clone(),
            computed: computed.clone(),
            state_checksum: state_checksum.to_string(),
            version: 1,
            degraded_mode,
            created_at: now.clone(),
            updated_at: now,
        };

        let envelope = self
            .append_ledger_and_span(
                tenant_id,
                actor_id,
                &id,
                "CREATE",
                state_checksum,
                serde_json::to_value(&record)?,
            )
            .await?;
        Ok((record, envelope))
    }

    pub async fn list_records(&self, tenant_id: &str) -> Result<Vec<FeatureRecord>, RepoError> {
        let sql = format!(
            "SELECT id, tenant_id, actor_id, payload_json, computed_json, state_checksum, version, degraded_mode, created_at, updated_at
             FROM {} WHERE tenant_id = ?1 ORDER BY updated_at DESC LIMIT 100",
            self.spec.table_name
        );
        let rows = sqlx::query(&sql)
            .bind(tenant_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(|r| self.row_to_record(&r)).collect()
    }

    pub async fn get_record(&self, tenant_id: &str, id: &str) -> Result<FeatureRecord, RepoError> {
        let sql = format!(
            "SELECT id, tenant_id, actor_id, payload_json, computed_json, state_checksum, version, degraded_mode, created_at, updated_at
             FROM {} WHERE tenant_id = ?1 AND id = ?2",
            self.spec.table_name
        );
        let row = sqlx::query(&sql)
            .bind(tenant_id)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(RepoError::NotFound)?;
        self.row_to_record(&row)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_record_optimistic(
        &self,
        tenant_id: &str,
        actor_id: &str,
        id: &str,
        expected_version: i64,
        payload: &Value,
        computed: &Value,
        state_checksum: &str,
        degraded_mode: bool,
    ) -> Result<(FeatureRecord, CloudEventEnvelope), RepoError> {
        let existing = self.get_record(tenant_id, id).await?;
        if existing.version != expected_version {
            return Err(RepoError::VersionConflict {
                expected: expected_version,
                actual: existing.version,
            });
        }
        let next_version = existing.version + 1;
        let now = Utc::now().to_rfc3339();
        let sql = format!(
            "UPDATE {} SET actor_id = ?1, payload_json = ?2, computed_json = ?3, state_checksum = ?4, version = ?5, degraded_mode = ?6, updated_at = ?7
             WHERE tenant_id = ?8 AND id = ?9 AND version = ?10",
            self.spec.table_name
        );
        let res = sqlx::query(&sql)
            .bind(actor_id)
            .bind(serde_json::to_string(payload)?)
            .bind(serde_json::to_string(computed)?)
            .bind(state_checksum)
            .bind(next_version)
            .bind(i64::from(degraded_mode))
            .bind(&now)
            .bind(tenant_id)
            .bind(id)
            .bind(expected_version)
            .execute(&self.pool)
            .await?;

        if res.rows_affected() == 0 {
            return Err(RepoError::VersionConflict {
                expected: expected_version,
                actual: next_version,
            });
        }

        let updated = FeatureRecord {
            id: existing.id.clone(),
            feature_code: self.spec.code.to_string(),
            tenant_id: tenant_id.to_string(),
            actor_id: actor_id.to_string(),
            payload: payload.clone(),
            computed: computed.clone(),
            state_checksum: state_checksum.to_string(),
            version: next_version,
            degraded_mode,
            created_at: existing.created_at,
            updated_at: now,
        };

        let envelope = self
            .append_ledger_and_span(
                tenant_id,
                actor_id,
                id,
                "UPDATE",
                state_checksum,
                serde_json::to_value(&updated)?,
            )
            .await?;
        Ok((updated, envelope))
    }

    pub async fn delete_record(
        &self,
        tenant_id: &str,
        actor_id: &str,
        id: &str,
    ) -> Result<CloudEventEnvelope, RepoError> {
        let existing = self.get_record(tenant_id, id).await?;
        let sql = format!(
            "DELETE FROM {} WHERE tenant_id = ?1 AND id = ?2",
            self.spec.table_name
        );
        sqlx::query(&sql)
            .bind(tenant_id)
            .bind(id)
            .execute(&self.pool)
            .await?;

        self.append_ledger_and_span(
            tenant_id,
            actor_id,
            id,
            "DELETE",
            &existing.state_checksum,
            json!({ "deleted_id": id, "previous_version": existing.version }),
        )
        .await
    }

    pub async fn recent_events(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<CloudEventEnvelope>, RepoError> {
        let sql = format!(
            "SELECT s.envelope_json
             FROM {p}_event_spans s
             INNER JOIN {p}_usage_ledger l ON l.id = s.ledger_id
             WHERE l.tenant_id = ?1 AND l.feature_code = ?2
             ORDER BY l.created_at DESC LIMIT 25",
            p = self.spec.prefix
        );
        let rows = sqlx::query(&sql)
            .bind(tenant_id)
            .bind(self.spec.code)
            .fetch_all(&self.pool)
            .await?;
        let mut events = Vec::with_capacity(rows.len());
        for row in rows {
            let raw: String = row.get("envelope_json");
            events.push(serde_json::from_str(&raw)?);
        }
        Ok(events)
    }

    pub async fn count_ledger_entries(&self, tenant_id: &str) -> Result<i64, RepoError> {
        let sql = format!(
            "SELECT COUNT(*) AS cnt FROM {}_usage_ledger WHERE tenant_id = ?1 AND feature_code = ?2",
            self.spec.prefix
        );
        let row = sqlx::query(&sql)
            .bind(tenant_id)
            .bind(self.spec.code)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.get("cnt"))
    }

    #[allow(clippy::too_many_arguments)]
    async fn append_ledger_and_span(
        &self,
        tenant_id: &str,
        actor_id: &str,
        record_id: &str,
        operation: &str,
        checksum: &str,
        data: Value,
    ) -> Result<CloudEventEnvelope, RepoError> {
        let ledger_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let envelope = CloudEventEnvelope::new(
            self.spec.code,
            self.spec.event_type,
            tenant_id,
            record_id,
            data,
        );

        let ledger_sql = format!(
            "INSERT INTO {}_usage_ledger
             (id, tenant_id, actor_id, feature_code, record_id, operation, cloudevent_id, cloudevent_type, checksum, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            self.spec.prefix
        );
        sqlx::query(&ledger_sql)
            .bind(&ledger_id)
            .bind(tenant_id)
            .bind(actor_id)
            .bind(self.spec.code)
            .bind(record_id)
            .bind(operation)
            .bind(&envelope.id)
            .bind(&envelope.event_type)
            .bind(checksum)
            .bind(&now)
            .execute(&self.pool)
            .await?;

        let span_sql = format!(
            "INSERT INTO {}_event_spans (id, ledger_id, tenant_id, envelope_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            self.spec.prefix
        );
        sqlx::query(&span_sql)
            .bind(Uuid::new_v4().to_string())
            .bind(&ledger_id)
            .bind(tenant_id)
            .bind(serde_json::to_string(&envelope)?)
            .bind(&now)
            .execute(&self.pool)
            .await?;

        Ok(envelope)
    }

    fn row_to_record(&self, row: &sqlx::sqlite::SqliteRow) -> Result<FeatureRecord, RepoError> {
        let payload_str: String = row.get("payload_json");
        let computed_str: String = row.get("computed_json");
        let degraded_int: i64 = row.get("degraded_mode");
        Ok(FeatureRecord {
            id: row.get("id"),
            feature_code: self.spec.code.to_string(),
            tenant_id: row.get("tenant_id"),
            actor_id: row.get("actor_id"),
            payload: serde_json::from_str(&payload_str)?,
            computed: serde_json::from_str(&computed_str)?,
            state_checksum: row.get("state_checksum"),
            version: row.get("version"),
            degraded_mode: degraded_int != 0,
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }
}

#[derive(Debug, Clone)]
pub struct ApiResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl ApiResponse {
    pub fn json(status: StatusCode, value: Value) -> Self {
        let mut headers = AuthError::security_headers();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        Self {
            status,
            headers,
            body: serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string()),
        }
    }

    pub fn raw_json(status: StatusCode, body: String) -> Self {
        let mut headers = AuthError::security_headers();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        Self {
            status,
            headers,
            body,
        }
    }

    pub fn sse(body: String) -> Self {
        let mut headers = AuthError::security_headers();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream"),
        );
        Self {
            status: StatusCode::OK,
            headers,
            body,
        }
    }
}

#[derive(Debug, Deserialize)]
struct PatchEnvelope {
    expected_version: i64,
    payload: Value,
}

pub type FeatureEvaluator =
    fn(&Value, &str, &SigningSecret, bool) -> Result<(Value, String), String>;

pub struct SingleFeatureApp {
    pub auth: Arc<MeetAuthGuard>,
    pub repo: Arc<SingleFeatureRepository>,
    pub signing_secret: SigningSecret,
    pub circuit_breaker: Arc<TenantCircuitBreaker>,
    pub rate_limiter: Arc<TenantRateLimiter>,
    evaluator: FeatureEvaluator,
}

impl SingleFeatureApp {
    pub fn new(
        auth: Arc<MeetAuthGuard>,
        repo: Arc<SingleFeatureRepository>,
        signing_secret: SigningSecret,
        rate_limit_capacity: f64,
        rate_limit_refill_per_sec: f64,
        evaluator: FeatureEvaluator,
    ) -> Self {
        Self {
            auth,
            repo,
            signing_secret,
            circuit_breaker: Arc::new(TenantCircuitBreaker::new(5, 30, 30)),
            rate_limiter: Arc::new(TenantRateLimiter::new(
                rate_limit_capacity,
                rate_limit_refill_per_sec,
            )),
            evaluator,
        }
    }

    fn match_route<'a>(&self, path: &'a str) -> Option<(Option<&'a str>, bool)> {
        let trimmed = path.trim_end_matches('/');
        let spec = self.repo.spec();
        for prefix in [spec.primary_route, spec.alias_route] {
            if trimmed == prefix {
                return Some((None, false));
            }
            if let Some(rest) = trimmed.strip_prefix(&format!("{prefix}/")) {
                if rest == "stream" {
                    return Some((None, true));
                }
                if !rest.is_empty() && !rest.contains('/') {
                    return Some((Some(rest), false));
                }
            }
        }
        None
    }

    pub async fn handle_request(
        &self,
        method: Method,
        path: &str,
        headers: &HeaderMap,
        body: &[u8],
    ) -> ApiResponse {
        let Some((record_id, is_stream)) = self.match_route(path) else {
            return ApiResponse::json(
                StatusCode::NOT_FOUND,
                json!({ "error": "route_not_found", "path": path }),
            );
        };

        let principal = match self.auth.authenticate_headers(headers).await {
            Ok(p) => p,
            Err(e) => {
                return ApiResponse::json(
                    e.status_code(),
                    json!({ "error": "auth_failed", "message": e.to_string() }),
                );
            }
        };

        let required_perm = match method {
            Method::GET => "meet:read",
            Method::POST | Method::PATCH | Method::DELETE => "meet:write",
            _ => {
                return ApiResponse::json(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "error": "method_not_allowed" }),
                );
            }
        };

        if let Err(e) = self
            .auth
            .authorize(&principal, &principal.tenant_id, required_perm)
        {
            let _ = self
                .auth
                .record_audit(
                    &principal.tenant_id,
                    &principal.actor_id,
                    required_perm,
                    "DENIED",
                    Some(&e.to_string()),
                )
                .await;
            return ApiResponse::json(
                e.status_code(),
                json!({ "error": "forbidden", "message": e.to_string() }),
            );
        }

        if !self.rate_limiter.try_acquire(&principal.tenant_id) {
            return ApiResponse::json(
                StatusCode::TOO_MANY_REQUESTS,
                json!({
                    "error": "rate_limit_exceeded",
                    "tenant_id": principal.tenant_id,
                    "feature": self.repo.spec().code
                }),
            );
        }

        if is_stream {
            if method != Method::GET {
                return ApiResponse::json(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "error": "stream_requires_get" }),
                );
            }
            return match self.repo.recent_events(&principal.tenant_id).await {
                Ok(events) => {
                    let frames: String = events.iter().map(|e| e.to_sse_frame()).collect();
                    ApiResponse::sse(frames)
                }
                Err(e) => ApiResponse::json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "stream_error", "message": e.to_string() }),
                ),
            };
        }

        let db_degraded = self
            .repo
            .is_tenant_degraded(&principal.tenant_id)
            .await
            .unwrap_or(false);
        let degraded = db_degraded || self.circuit_breaker.is_open(&principal.tenant_id);

        match (method, record_id) {
            (Method::GET, None) => match self.repo.list_records(&principal.tenant_id).await {
                Ok(records) => ApiResponse::json(
                    StatusCode::OK,
                    json!({
                        "feature": self.repo.spec().code,
                        "tenant_id": principal.tenant_id,
                        "degraded_mode": degraded,
                        "items": records
                    }),
                ),
                Err(e) => ApiResponse::json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "db_error", "message": e.to_string() }),
                ),
            },
            (Method::GET, Some(id)) => match self.repo.get_record(&principal.tenant_id, id).await {
                Ok(record) => ApiResponse::json(StatusCode::OK, json!(record)),
                Err(RepoError::NotFound) => ApiResponse::json(
                    StatusCode::NOT_FOUND,
                    json!({ "error": "not_found", "id": id }),
                ),
                Err(e) => ApiResponse::json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "db_error", "message": e.to_string() }),
                ),
            },
            (Method::POST, None) => {
                let idem_key = headers
                    .get("idempotency-key")
                    .and_then(|v| v.to_str().ok())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                if let Some(key) = idem_key {
                    if let Ok(Some((status, cached))) = self
                        .repo
                        .find_idempotent_response(&principal.tenant_id, key)
                        .await
                    {
                        return ApiResponse::raw_json(
                            StatusCode::from_u16(status).unwrap_or(StatusCode::CREATED),
                            cached,
                        );
                    }
                }

                let payload: Value = match serde_json::from_slice(body) {
                    Ok(v) => v,
                    Err(e) => {
                        return ApiResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({ "error": "invalid_json", "message": e.to_string() }),
                        );
                    }
                };

                let (computed, checksum) = match (self.evaluator)(
                    &payload,
                    &principal.tenant_id,
                    &self.signing_secret,
                    degraded,
                ) {
                    Ok(res) => res,
                    Err(msg) => {
                        return ApiResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({ "error": "validation_failed", "message": msg }),
                        );
                    }
                };

                match self
                    .repo
                    .create_record(
                        &principal.tenant_id,
                        &principal.actor_id,
                        &payload,
                        &computed,
                        &checksum,
                        degraded,
                    )
                    .await
                {
                    Ok((record, envelope)) => {
                        self.circuit_breaker.record_success(&principal.tenant_id);
                        let resp_val = json!({ "record": record, "cloudevent": envelope });
                        let resp_str =
                            serde_json::to_string(&resp_val).unwrap_or_else(|_| "{}".to_string());
                        if let Some(key) = idem_key {
                            let _ = self
                                .repo
                                .save_idempotent_response(
                                    &principal.tenant_id,
                                    key,
                                    &record.id,
                                    StatusCode::CREATED.as_u16(),
                                    &resp_str,
                                )
                                .await;
                        }
                        ApiResponse::raw_json(StatusCode::CREATED, resp_str)
                    }
                    Err(e) => {
                        self.circuit_breaker.record_failure(&principal.tenant_id);
                        ApiResponse::json(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            json!({ "error": "persist_failed", "message": e.to_string() }),
                        )
                    }
                }
            }
            (Method::PATCH, Some(id)) => {
                let patch: PatchEnvelope = match serde_json::from_slice(body) {
                    Ok(p) => p,
                    Err(e) => {
                        return ApiResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({ "error": "invalid_patch_body", "message": e.to_string() }),
                        );
                    }
                };

                let (computed, checksum) = match (self.evaluator)(
                    &patch.payload,
                    &principal.tenant_id,
                    &self.signing_secret,
                    degraded,
                ) {
                    Ok(res) => res,
                    Err(msg) => {
                        return ApiResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({ "error": "validation_failed", "message": msg }),
                        );
                    }
                };

                match self
                    .repo
                    .update_record_optimistic(
                        &principal.tenant_id,
                        &principal.actor_id,
                        id,
                        patch.expected_version,
                        &patch.payload,
                        &computed,
                        &checksum,
                        degraded,
                    )
                    .await
                {
                    Ok((record, envelope)) => ApiResponse::json(
                        StatusCode::OK,
                        json!({ "record": record, "cloudevent": envelope }),
                    ),
                    Err(RepoError::NotFound) => ApiResponse::json(
                        StatusCode::NOT_FOUND,
                        json!({ "error": "not_found", "id": id }),
                    ),
                    Err(RepoError::VersionConflict { expected, actual }) => ApiResponse::json(
                        StatusCode::CONFLICT,
                        json!({
                            "error": "version_conflict",
                            "expected_version": expected,
                            "actual_version": actual
                        }),
                    ),
                    Err(e) => ApiResponse::json(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "error": "update_failed", "message": e.to_string() }),
                    ),
                }
            }
            (Method::DELETE, Some(id)) => {
                match self
                    .repo
                    .delete_record(&principal.tenant_id, &principal.actor_id, id)
                    .await
                {
                    Ok(envelope) => ApiResponse::json(
                        StatusCode::OK,
                        json!({ "deleted": true, "id": id, "cloudevent": envelope }),
                    ),
                    Err(RepoError::NotFound) => ApiResponse::json(
                        StatusCode::NOT_FOUND,
                        json!({ "error": "not_found", "id": id }),
                    ),
                    Err(e) => ApiResponse::json(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "error": "delete_failed", "message": e.to_string() }),
                    ),
                }
            }
            _ => ApiResponse::json(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "error": "method_not_allowed" }),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circuit_breaker_opens_at_threshold_and_resets_on_success() {
        let cb = TenantCircuitBreaker::new(3, 30, 30);
        assert!(!cb.is_open("t1"));
        assert!(!cb.record_failure("t1"));
        assert!(!cb.record_failure("t1"));
        assert!(cb.record_failure("t1"));
        assert!(cb.is_open("t1"));
        cb.record_success("t1");
        assert!(!cb.is_open("t1"));
    }

    #[test]
    fn rate_limiter_enforces_token_bucket_capacity() {
        let rl = TenantRateLimiter::new(2.0, 0.0);
        assert!(rl.try_acquire("t1"));
        assert!(rl.try_acquire("t1"));
        assert!(!rl.try_acquire("t1"));
        assert!(rl.try_acquire("t2"));
    }

    #[test]
    fn cloudevent_sse_frame_formats_standard_fields() {
        let env = CloudEventEnvelope::new(
            "R10-F01",
            "com.sonora.r10.test.v1",
            "tenant-1",
            "rec-1",
            json!({"ok": true}),
        );
        let frame = env.to_sse_frame();
        assert!(frame.contains("event: com.sonora.r10.test.v1"));
        assert!(frame.contains("\"specversion\":\"1.0\""));
    }
}
