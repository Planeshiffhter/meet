PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS meet_r10_f18_degraded_tenants (
    tenant_id TEXT PRIMARY KEY NOT NULL,
    reason TEXT NOT NULL,
    activated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS meet_r10_f18_idempotency_keys (
    tenant_id TEXT NOT NULL,
    feature_code TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    record_id TEXT NOT NULL,
    status_code INTEGER NOT NULL,
    response_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (tenant_id, feature_code, idempotency_key)
);

CREATE TABLE IF NOT EXISTS meet_r10_f18_usage_ledger (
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

CREATE INDEX IF NOT EXISTS idx_meet_r10_f18_usage_tenant_feature
    ON meet_r10_f18_usage_ledger (tenant_id, feature_code, created_at);

CREATE TABLE IF NOT EXISTS meet_r10_f18_event_spans (
    id TEXT PRIMARY KEY NOT NULL,
    ledger_id TEXT NOT NULL,
    tenant_id TEXT NOT NULL,
    envelope_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    FOREIGN KEY (ledger_id) REFERENCES meet_r10_f18_usage_ledger(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_meet_r10_f18_spans_tenant_ledger
    ON meet_r10_f18_event_spans (tenant_id, ledger_id);

CREATE TABLE IF NOT EXISTS meet_security_audit_ledger_f18 (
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

CREATE INDEX IF NOT EXISTS idx_meet_security_audit_ledger_f18_tenant
    ON meet_security_audit_ledger_f18 (tenant_id, updated_at);

-- Ordinary optimistic updates cannot relabel ciphertext to another room or
-- change its key. Re-keying requires a separate authenticated migration.
CREATE TRIGGER IF NOT EXISTS meet_r10_f18_room_binding
BEFORE UPDATE ON meet_security_audit_ledger_f18
WHEN NEW.tenant_id IS NOT OLD.tenant_id
  OR json_extract(NEW.computed_json, '$.vault_scope') IS NOT json_extract(OLD.computed_json, '$.vault_scope')
  OR json_extract(NEW.computed_json, '$.client_key_commitment_sha256') IS NOT json_extract(OLD.computed_json, '$.client_key_commitment_sha256')
BEGIN
    SELECT RAISE(ABORT, 'vault room and key binding changed');
END;
