use chrono::{DateTime, Duration, Utc};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use meet_auth_guard::{AuthError, MeetAuthGuard, SigningSecret};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection, SqlitePool};
use tokio::sync::broadcast;
mod resilience;
pub use resilience::{Permit, ResilienceStore, SqliteResilience, StoreResult};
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
        let payload = json!(self).to_string();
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
    #[error("idempotency key does not match this request")]
    KeyConflict,
    #[error("event cursor not found")]
    InvalidCursor,
    #[error("invalid feature specification")]
    InvalidSpec,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

#[derive(Clone)]
struct Write<'a> {
    tenant_id: &'a str,
    actor_id: &'a str,
    payload: &'a Value,
    computed: &'a Value,
    state_checksum: &'a str,
    degraded_mode: bool,
}

#[derive(Clone)]
pub struct SingleFeatureRepository {
    pool: SqlitePool,
    spec: FeatureSpec,
    notifications: broadcast::Sender<()>,
}

impl SingleFeatureRepository {
    pub async fn new(
        pool: SqlitePool,
        spec: FeatureSpec,
        migration_sql: &str,
    ) -> Result<Self, RepoError> {
        for name in [spec.table_name, spec.prefix] {
            if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                return Err(RepoError::InvalidSpec);
            }
        }
        if spec.event_type.contains(['\n', '\r']) || spec.code.is_empty() {
            return Err(RepoError::InvalidSpec);
        }
        // Connection pragmas must be applied before the migration transaction.
        let mut conn = pool.acquire().await?;
        sqlx::query("PRAGMA foreign_keys=ON")
            .execute(&mut *conn)
            .await?;
        sqlx::query("PRAGMA journal_mode=WAL")
            .execute(&mut *conn)
            .await?;
        use sqlx::Connection;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let schema = migration_sql
            .lines()
            .filter(|l| {
                !matches!(
                    l.trim(),
                    "PRAGMA foreign_keys = ON;" | "PRAGMA journal_mode = WAL;"
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        sqlx::raw_sql(&schema).execute(&mut *tx).await?;
        let p = spec.prefix;
        let fields: Vec<String> = sqlx::query_scalar(&format!(
            "SELECT name FROM pragma_table_info('{p}_idempotency_keys')"
        ))
        .fetch_all(&mut *tx)
        .await?;
        for column in ["request_sha256", "actor_id"] {
            if !fields.iter().any(|f| f == column) {
                sqlx::query(&format!(
                    "ALTER TABLE {p}_idempotency_keys ADD COLUMN {column} TEXT"
                ))
                .execute(&mut *tx)
                .await?;
            }
        }
        sqlx::raw_sql(&format!("
            CREATE TRIGGER IF NOT EXISTS {p}_immutable_update BEFORE UPDATE ON {p}_usage_ledger
            BEGIN SELECT RAISE(ABORT, 'append only ledger'); END;
            CREATE TRIGGER IF NOT EXISTS {p}_immutable_delete BEFORE DELETE ON {p}_usage_ledger
            BEGIN SELECT RAISE(ABORT, 'append only ledger'); END;
            CREATE TRIGGER IF NOT EXISTS {p}_immutable_replace BEFORE INSERT ON {p}_usage_ledger
            WHEN EXISTS (SELECT 1 FROM {p}_usage_ledger WHERE id=NEW.id)
            BEGIN SELECT RAISE(ABORT, 'append only ledger'); END;
            CREATE TRIGGER IF NOT EXISTS {p}_immutable_event_identity BEFORE INSERT ON {p}_usage_ledger
            WHEN EXISTS (SELECT 1 FROM {p}_usage_ledger
                WHERE tenant_id=NEW.tenant_id AND feature_code=NEW.feature_code AND cloudevent_id=NEW.cloudevent_id)
            BEGIN SELECT RAISE(ABORT, 'duplicate event identity'); END;
            CREATE TRIGGER IF NOT EXISTS {p}_span_update BEFORE UPDATE ON {p}_event_spans
            BEGIN SELECT RAISE(ABORT, 'append only stream'); END;
            CREATE TRIGGER IF NOT EXISTS {p}_span_delete BEFORE DELETE ON {p}_event_spans
            BEGIN SELECT RAISE(ABORT, 'append only stream'); END;
            CREATE TRIGGER IF NOT EXISTS {p}_span_identity BEFORE INSERT ON {p}_event_spans
            WHEN EXISTS (SELECT 1 FROM {p}_event_spans WHERE id=NEW.id)
              OR EXISTS (SELECT 1 FROM {p}_event_spans WHERE ledger_id=NEW.ledger_id)
              OR NOT EXISTS (SELECT 1 FROM {p}_usage_ledger WHERE id=NEW.ledger_id AND tenant_id=NEW.tenant_id)
            BEGIN SELECT RAISE(ABORT, 'invalid event link'); END;
            CREATE INDEX IF NOT EXISTS {p}_span_by_ledger ON {p}_event_spans(ledger_id);
            CREATE UNIQUE INDEX IF NOT EXISTS {p}_cursor ON {p}_usage_ledger(tenant_id, feature_code, cloudevent_id);
            CREATE INDEX IF NOT EXISTS {p}_events_tenant ON {p}_event_spans(tenant_id);
            CREATE TABLE IF NOT EXISTS meet_resilience (
                feature TEXT NOT NULL, tenant TEXT NOT NULL, tokens REAL NOT NULL, updated INTEGER NOT NULL,
                failures TEXT NOT NULL DEFAULT '[]', until_ms INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY(feature,tenant)
            );
        ")).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Self {
            pool,
            spec,
            notifications: broadcast::channel(64).0,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.notifications.subscribe()
    }

    fn notify(&self) {
        // Subscribers use durable SQLite cursors. No receiver is normal between requests.
        let _ = self.notifications.send(());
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

    async fn find_idempotent_response(
        &self,
        conn: &mut SqliteConnection,
        tenant: &str,
        actor: &str,
        key: &str,
        hash: &str,
    ) -> Result<Option<String>, RepoError> {
        let sql = format!("SELECT actor_id, request_sha256, response_json, status_code FROM {}_idempotency_keys WHERE tenant_id=? AND feature_code=? AND idempotency_key=?",self.spec.prefix);
        let Some(row) = sqlx::query(&sql)
            .bind(tenant)
            .bind(self.spec.code)
            .bind(key)
            .fetch_optional(conn)
            .await?
        else {
            return Ok(None);
        };
        if row.try_get::<Option<String>, _>("actor_id")?.as_deref() != Some(actor)
            || row
                .try_get::<Option<String>, _>("request_sha256")?
                .as_deref()
                != Some(hash)
            || row.try_get::<i64, _>("status_code")? != 201
        {
            return Err(RepoError::KeyConflict);
        }
        let response: String = row.try_get("response_json")?;
        serde_json::from_str::<Value>(&response)?;
        Ok(Some(response))
    }

    async fn insert(
        &self,
        tx: &mut SqliteConnection,
        write: &Write<'_>,
    ) -> Result<(FeatureRecord, CloudEventEnvelope), RepoError> {
        let Write {
            tenant_id,
            actor_id,
            payload,
            computed,
            state_checksum,
            degraded_mode,
        } = *write;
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
            .execute(&mut *tx)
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
                tx,
                tenant_id,
                actor_id,
                &id,
                "CREATE",
                state_checksum,
                json!({"operation":"CREATE","id":id,"version":1,"checksum":state_checksum}),
            )
            .await?;
        Ok((record, envelope))
    }

    async fn create_record(
        &self,
        write: Write<'_>,
        key: Option<(&str, &str)>,
    ) -> Result<String, RepoError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some((key, hash)) = key {
            if let Some(body) = self
                .find_idempotent_response(&mut tx, write.tenant_id, write.actor_id, key, hash)
                .await?
            {
                tx.commit().await?;
                return Ok(body);
            }
        }
        let (record, event) = self.insert(&mut tx, &write).await?;
        let body = serde_json::to_string(&json!({"record":record,"cloudevent":event}))?;
        if let Some((key, hash)) = key {
            let sql=format!("INSERT INTO {}_idempotency_keys
                (tenant_id, feature_code, idempotency_key, record_id, status_code, response_json, created_at, request_sha256, actor_id)
                VALUES (?, ?, ?, ?, 201, ?, ?, ?, ?)",self.spec.prefix);
            sqlx::query(&sql)
                .bind(write.tenant_id)
                .bind(self.spec.code)
                .bind(key)
                .bind(&record.id)
                .bind(&body)
                .bind(&record.created_at)
                .bind(hash)
                .bind(write.actor_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.notify();
        Ok(body)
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
        let mut conn = self.pool.acquire().await?;
        self.get_on(&mut conn, tenant_id, id).await
    }

    async fn get_on(
        &self,
        conn: &mut SqliteConnection,
        tenant_id: &str,
        id: &str,
    ) -> Result<FeatureRecord, RepoError> {
        let sql = format!(
            "SELECT id, tenant_id, actor_id, payload_json, computed_json, state_checksum, version, degraded_mode, created_at, updated_at
             FROM {} WHERE tenant_id = ?1 AND id = ?2",
            self.spec.table_name
        );
        let row = sqlx::query(&sql)
            .bind(tenant_id)
            .bind(id)
            .fetch_optional(conn)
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
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let existing = self.get_on(&mut tx, tenant_id, id).await?;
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
            .execute(&mut *tx)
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
            .append_ledger_and_span(&mut tx,
                tenant_id,
                actor_id,
                id,
                "UPDATE",
                state_checksum,
                json!({"operation":"UPDATE","id":id,"version":next_version,"checksum":state_checksum}),
            )
            .await?;
        tx.commit().await?;
        self.notify();
        Ok((updated, envelope))
    }

    pub async fn delete_record(
        &self,
        tenant_id: &str,
        actor_id: &str,
        id: &str,
    ) -> Result<CloudEventEnvelope, RepoError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let existing = self.get_on(&mut tx, tenant_id, id).await?;
        let sql = format!(
            "DELETE FROM {} WHERE tenant_id = ?1 AND id = ?2",
            self.spec.table_name
        );
        sqlx::query(&sql)
            .bind(tenant_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;

        // Keep a tombstone for the key, without retaining the deleted payload.
        sqlx::query(&format!("UPDATE {}_idempotency_keys SET response_json='null', status_code=410 WHERE tenant_id=? AND feature_code=? AND record_id=?",self.spec.prefix))
            .bind(tenant_id).bind(self.spec.code).bind(id).execute(&mut *tx).await?;
        let event = self
            .append_ledger_and_span(
                &mut tx,
                tenant_id,
                actor_id,
                id,
                "DELETE",
                &existing.state_checksum,
                json!({ "deleted_id": id, "previous_version": existing.version }),
            )
            .await?;
        tx.commit().await?;
        self.notify();
        Ok(event)
    }

    pub async fn recent_events(&self, tenant: &str) -> Result<Vec<CloudEventEnvelope>, RepoError> {
        self.events_after(tenant, None).await
    }

    pub async fn events_after(
        &self,
        tenant: &str,
        cursor: Option<&str>,
    ) -> Result<Vec<CloudEventEnvelope>, RepoError> {
        let p = self.spec.prefix;
        let (start, order) = if cursor == Some("") {
            (0, "ASC")
        } else if let Some(id) = cursor {
            let sql=format!("SELECT s.rowid FROM {p}_event_spans s JOIN {p}_usage_ledger l ON l.id=s.ledger_id AND s.tenant_id=l.tenant_id WHERE l.tenant_id=? AND l.feature_code=? AND l.cloudevent_id=?");
            let seq: i64 = sqlx::query_scalar(&sql)
                .bind(tenant)
                .bind(self.spec.code)
                .bind(id)
                .fetch_optional(&self.pool)
                .await?
                .ok_or(RepoError::InvalidCursor)?;
            (seq, "ASC")
        } else {
            (0, "DESC")
        };
        let sql=format!("SELECT s.envelope_json FROM {p}_event_spans s JOIN {p}_usage_ledger l ON l.id=s.ledger_id AND l.tenant_id=s.tenant_id
                        WHERE s.tenant_id=? AND l.feature_code=? AND s.rowid>? ORDER BY s.rowid {order} LIMIT 25");
        let rows: Vec<String> = sqlx::query_scalar(&sql)
            .bind(tenant)
            .bind(self.spec.code)
            .bind(start)
            .fetch_all(&self.pool)
            .await?;
        let mut events = rows
            .into_iter()
            .map(|raw| serde_json::from_str::<CloudEventEnvelope>(&raw))
            .collect::<Result<Vec<_>, _>>()?;
        if cursor.is_none() {
            events.reverse();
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
        Ok(row.try_get("cnt")?)
    }

    #[allow(clippy::too_many_arguments)]
    async fn append_ledger_and_span(
        &self,
        conn: &mut SqliteConnection,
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
            .execute(&mut *conn)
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
            .execute(&mut *conn)
            .await?;

        Ok(envelope)
    }

    fn row_to_record(&self, row: &sqlx::sqlite::SqliteRow) -> Result<FeatureRecord, RepoError> {
        let payload_str: String = row.try_get("payload_json")?;
        let computed_str: String = row.try_get("computed_json")?;
        let degraded_int: i64 = row.try_get("degraded_mode")?;
        Ok(FeatureRecord {
            id: row.try_get("id")?,
            feature_code: self.spec.code.to_string(),
            tenant_id: row.try_get("tenant_id")?,
            actor_id: row.try_get("actor_id")?,
            payload: serde_json::from_str(&payload_str)?,
            computed: serde_json::from_str(&computed_str)?,
            state_checksum: row.try_get("state_checksum")?,
            version: row.try_get("version")?,
            degraded_mode: degraded_int != 0,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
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
            body: value.to_string(),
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
#[serde(deny_unknown_fields)]
struct PatchEnvelope {
    expected_version: i64,
    payload: Value,
}

pub type FeatureEvaluator =
    fn(&Value, &str, &SigningSecret, bool) -> Result<(Value, String), String>;

fn unavailable() -> ApiResponse {
    ApiResponse::json(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"error":"storage_unavailable","retryable":true,"correlation_id":Uuid::new_v4()}),
    )
}

pub struct SingleFeatureApp {
    pub auth: Arc<MeetAuthGuard>,
    pub repo: Arc<SingleFeatureRepository>,
    pub signing_secret: SigningSecret,
    evaluator: FeatureEvaluator,
    shared: Arc<dyn ResilienceStore>,
    scoped: bool,
    retain_input: bool,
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
        let shared = Arc::new(SqliteResilience::new(
            repo.pool.clone(),
            repo.spec.code,
            rate_limit_capacity,
            rate_limit_refill_per_sec,
        ));
        Self {
            shared,
            scoped: false,
            retain_input: true,
            auth,
            repo,
            signing_secret,
            evaluator,
        }
    }

    /// Limit this application to explicit feature grants. Generic administrator roles
    /// do not implicitly unlock sensitive feature data.
    pub fn scoped(mut self, retain_input: bool) -> Self {
        self.scoped = true;
        self.retain_input = retain_input;
        self
    }

    /// Derive the storage partition exclusively from the authenticated credential.
    /// F18 uses one revocable device key per room. A signed session cannot stand
    /// in for a device key because it cannot be revoked individually.
    pub fn storage_partition(
        &self,
        principal: &meet_auth_guard::VerifiedPrincipal,
    ) -> Result<(String, Option<String>), AuthError> {
        if self.repo.spec().code != "R10-F18" {
            return Ok((principal.tenant_id.clone(), None));
        }
        let deny = || AuthError::Forbidden("one vault device room grant required".into());
        let mut rooms = principal
            .permissions
            .iter()
            .filter_map(|g| g.strip_prefix("R10-F18:room:"));
        let room = rooms.next().ok_or_else(deny)?;
        if principal.auth_method != meet_auth_guard::AuthMethod::ApiKey
            || rooms.next().is_some()
            || room.is_empty()
            || room.len() > 128
            || !room
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
        {
            return Err(deny());
        }
        let binding = serde_json::to_vec(&(&principal.tenant_id, room)).map_err(|_| deny())?;
        Ok((
            format!("vault:{}", sha256_hex(&binding)),
            Some(room.to_owned()),
        ))
    }

    pub fn check_access(
        &self,
        principal: &meet_auth_guard::VerifiedPrincipal,
        write: bool,
    ) -> Result<(), AuthError> {
        let permission = if write { "meet:write" } else { "meet:read" };
        if self.scoped {
            let grant = format!("{}:{}", self.repo.spec().code, permission);
            if !principal.permissions.contains(&grant) {
                return Err(AuthError::Forbidden("feature grant required".to_owned()));
            }
            self.auth.authorize(principal, &principal.tenant_id, &grant)
        } else {
            self.auth
                .authorize(principal, &principal.tenant_id, permission)
        }
    }

    pub fn with_resilience(mut self, store: Arc<dyn ResilienceStore>) -> Self {
        self.shared = store;
        self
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
                return ApiResponse::json(e.status_code(), json!({ "error": "auth_failed" }));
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

        if let Err(e) = self.check_access(&principal, required_perm == "meet:write") {
            if self
                .auth
                .record_audit(
                    &principal.tenant_id,
                    &principal.actor_id,
                    required_perm,
                    "DENIED",
                    Some(&e.to_string()),
                )
                .await
                .is_err()
            {
                return unavailable();
            }
            return ApiResponse::json(
                e.status_code(),
                json!({ "error": "forbidden", "message": e.to_string() }),
            );
        }

        let Ok((partition, room)) = self.storage_partition(&principal) else {
            return ApiResponse::json(
                StatusCode::FORBIDDEN,
                json!({"error":"room_grant_required"}),
            );
        };

        let permit = match self.shared.acquire(&principal.tenant_id).await {
            Ok(v) => v,
            Err(_) => return unavailable(),
        };
        if !permit.allowed {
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
            if headers.get_all("last-event-id").iter().count() > 1 {
                return ApiResponse::json(
                    StatusCode::BAD_REQUEST,
                    json!({"error":"ambiguous_cursor"}),
                );
            }
            let cursor = match headers.get("last-event-id").map(|v| v.to_str()).transpose() {
                Ok(v) => v,
                Err(_) => {
                    return ApiResponse::json(
                        StatusCode::BAD_REQUEST,
                        json!({"error":"invalid_cursor"}),
                    )
                }
            };
            return match self.repo.events_after(&partition, cursor).await {
                Err(RepoError::InvalidCursor) => {
                    ApiResponse::json(StatusCode::CONFLICT, json!({"error":"unknown_cursor"}))
                }
                Ok(events) => {
                    let frames: String = events.iter().map(|e| e.to_sse_frame()).collect();
                    ApiResponse::sse(frames)
                }
                Err(_) => unavailable(),
            };
        }

        let degraded = match self.repo.is_tenant_degraded(&principal.tenant_id).await {
            Ok(v) => v || permit.degraded,
            Err(_) => return unavailable(),
        };

        match (method, record_id) {
            (Method::GET, None) => match self.repo.list_records(&partition).await {
                Ok(records) => ApiResponse::json(
                    StatusCode::OK,
                    json!({
                        "feature": self.repo.spec().code,
                        "tenant_id": principal.tenant_id,
                        "degraded_mode": degraded,
                        "items": records
                    }),
                ),
                Err(_) => unavailable(),
            },
            (Method::GET, Some(id)) => match self.repo.get_record(&partition, id).await {
                Ok(record) => ApiResponse::json(StatusCode::OK, json!(record)),
                Err(RepoError::NotFound) => ApiResponse::json(
                    StatusCode::NOT_FOUND,
                    json!({ "error": "not_found", "id": id }),
                ),
                Err(_) => unavailable(),
            },
            (Method::POST, None) => {
                let request_hash = sha256_hex(body);
                let idem_key = match headers.get("idempotency-key") {
                    None => None,
                    Some(value) => match value.to_str() {
                        Ok(v)
                            if !v.trim().is_empty()
                                && v.len() <= 128
                                && headers.get_all("idempotency-key").iter().count() == 1 =>
                        {
                            Some((v.trim(), request_hash.as_str()))
                        }
                        _ => {
                            return ApiResponse::json(
                                StatusCode::BAD_REQUEST,
                                json!({"error":"invalid_idempotency_key"}),
                            )
                        }
                    },
                };

                let payload: Value = match serde_json::from_slice(body) {
                    Ok(v) => v,
                    Err(e) => {
                        return ApiResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({ "error": "invalid_json", "message": e.to_string() }),
                        );
                    }
                };

                if room.as_deref().is_some_and(|id| {
                    payload.get("vault_scope").and_then(Value::as_str) != Some(id)
                }) {
                    return ApiResponse::json(
                        StatusCode::FORBIDDEN,
                        json!({"error":"room_mismatch"}),
                    );
                }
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

                let write = Write {
                    tenant_id: &partition,
                    actor_id: &principal.actor_id,
                    payload: if self.retain_input {
                        &payload
                    } else {
                        &Value::Null
                    },
                    computed: &computed,
                    state_checksum: &checksum,
                    degraded_mode: degraded,
                };
                match self.repo.create_record(write, idem_key).await {
                    Ok(response) => {
                        // A durable success must never be presented as a failed write.
                        if self
                            .shared
                            .outcome(&principal.tenant_id, true)
                            .await
                            .is_err()
                        {
                            eprintln!("meet-ops: unable to update the shared circuit after commit");
                        }
                        ApiResponse::raw_json(StatusCode::CREATED, response)
                    }
                    Err(RepoError::KeyConflict) => ApiResponse::json(
                        StatusCode::CONFLICT,
                        json!({"error":"idempotency_conflict"}),
                    ),
                    Err(_) => {
                        if self
                            .shared
                            .outcome(&principal.tenant_id, false)
                            .await
                            .is_err()
                        {
                            return unavailable();
                        }
                        unavailable()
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

                if room.as_deref().is_some_and(|id| {
                    patch.payload.get("vault_scope").and_then(Value::as_str) != Some(id)
                }) {
                    return ApiResponse::json(
                        StatusCode::FORBIDDEN,
                        json!({"error":"room_mismatch"}),
                    );
                }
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
                        &partition,
                        &principal.actor_id,
                        id,
                        patch.expected_version,
                        if self.retain_input {
                            &patch.payload
                        } else {
                            &Value::Null
                        },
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
                    Err(_) => unavailable(),
                }
            }
            (Method::DELETE, Some(id)) => {
                match self
                    .repo
                    .delete_record(&partition, &principal.actor_id, id)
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
                    Err(_) => unavailable(),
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
