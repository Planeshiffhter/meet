PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS meet_r10_f27_degraded_tenants (
    tenant_id TEXT PRIMARY KEY NOT NULL,
    reason TEXT NOT NULL,
    activated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS meet_r10_f27_idempotency_keys (
    tenant_id TEXT NOT NULL,
    feature_code TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    record_id TEXT NOT NULL,
    status_code INTEGER NOT NULL,
    response_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (tenant_id, feature_code, idempotency_key)
);

CREATE TABLE IF NOT EXISTS meet_r10_f27_usage_ledger (
    id TEXT PRIMARY KEY NOT NULL,
    tenant_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    feature_code TEXT NOT NULL,
    record_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    cloudevent_id TEXT NOT NULL,
    cloudevent_type TEXT NOT NULL,
    checksum TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_meet_r10_f27_usage_tenant_feature
    ON meet_r10_f27_usage_ledger (tenant_id, feature_code, created_at);

CREATE TABLE IF NOT EXISTS meet_r10_f27_event_spans (
    id TEXT PRIMARY KEY NOT NULL,
    ledger_id TEXT NOT NULL,
    tenant_id TEXT NOT NULL,
    envelope_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    FOREIGN KEY (ledger_id) REFERENCES meet_r10_f27_usage_ledger(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_meet_r10_f27_spans_tenant_ledger
    ON meet_r10_f27_event_spans (tenant_id, ledger_id);

CREATE TABLE IF NOT EXISTS meet_enterprise_scim_sync_f27 (
    id TEXT PRIMARY KEY NOT NULL,
    tenant_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    computed_json TEXT NOT NULL,
    state_checksum TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    degraded_mode INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_meet_enterprise_scim_sync_f27_tenant
    ON meet_enterprise_scim_sync_f27 (tenant_id, updated_at);

-- A submitted prior digest is an optimistic precondition, never the source of
-- history. Use the tenant's committed tip within the same transaction as CRUD.
CREATE TABLE IF NOT EXISTS meet_r10_f27_audit (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    record_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    previous_hash TEXT NOT NULL,
    entry_hash TEXT NOT NULL,
    UNIQUE(tenant_id, previous_hash),
    UNIQUE(tenant_id, entry_hash)
);
CREATE INDEX IF NOT EXISTS meet_r10_f27_tenant_tip ON meet_r10_f27_audit(tenant_id, sequence DESC);
CREATE TRIGGER IF NOT EXISTS meet_r10_f27_immutable_audit_update BEFORE UPDATE ON meet_r10_f27_audit
BEGIN SELECT RAISE(ABORT, 'immutable SCIM audit'); END;
CREATE TRIGGER IF NOT EXISTS meet_r10_f27_immutable_audit_delete BEFORE DELETE ON meet_r10_f27_audit
BEGIN SELECT RAISE(ABORT, 'immutable SCIM audit'); END;
CREATE TRIGGER IF NOT EXISTS meet_r10_f27_guard_insert BEFORE INSERT ON meet_r10_f27_audit
WHEN NEW.previous_hash IS NOT COALESCE(
    (SELECT entry_hash FROM meet_r10_f27_audit WHERE tenant_id=NEW.tenant_id ORDER BY sequence DESC LIMIT 1),
    lower(hex(zeroblob(32))))
    OR EXISTS (SELECT 1 FROM meet_r10_f27_audit WHERE sequence=NEW.sequence OR
        (tenant_id=NEW.tenant_id AND (entry_hash=NEW.entry_hash OR previous_hash=NEW.previous_hash)))
BEGIN SELECT RAISE(ABORT, 'invalid SCIM audit predecessor or duplicate'); END;

CREATE TRIGGER IF NOT EXISTS meet_r10_f27_audit_insert AFTER INSERT ON meet_enterprise_scim_sync_f27
BEGIN
    INSERT INTO meet_r10_f27_audit(tenant_id,actor_id,record_id,version,previous_hash,entry_hash)
    VALUES (NEW.tenant_id,NEW.actor_id,NEW.id,NEW.version,
            lower(json_extract(NEW.payload_json,'$.prev_audit_hash')),
            json_extract(NEW.computed_json,'$.immutable_audit_hash_sha256'));
END;

CREATE TRIGGER IF NOT EXISTS meet_r10_f27_audit_update AFTER UPDATE ON meet_enterprise_scim_sync_f27
BEGIN
    INSERT INTO meet_r10_f27_audit(tenant_id,actor_id,record_id,version,previous_hash,entry_hash)
    VALUES (NEW.tenant_id,NEW.actor_id,NEW.id,NEW.version,
            lower(json_extract(NEW.payload_json,'$.prev_audit_hash')),
            json_extract(NEW.computed_json,'$.immutable_audit_hash_sha256'));
END;
