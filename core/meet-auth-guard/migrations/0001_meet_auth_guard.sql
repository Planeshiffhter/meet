-- Centralized fail-closed authentication, API key registry, and audit log (SQLite WAL)
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS meet_auth_api_keys (
    id TEXT PRIMARY KEY NOT NULL,
    tenant_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    key_prefix TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    roles_json TEXT NOT NULL,
    permissions_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT,
    revoked_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_meet_auth_api_keys_tenant_actor
    ON meet_auth_api_keys (tenant_id, actor_id);

CREATE INDEX IF NOT EXISTS idx_meet_auth_api_keys_hash
    ON meet_auth_api_keys (key_hash);

CREATE TABLE IF NOT EXISTS meet_auth_audit_events (
    id TEXT PRIMARY KEY NOT NULL,
    tenant_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    action TEXT NOT NULL,
    outcome TEXT NOT NULL,
    reason TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_meet_auth_audit_tenant_created
    ON meet_auth_audit_events (tenant_id, created_at);

CREATE TABLE IF NOT EXISTS meet_auth_disabled_actors (
    tenant_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    disabled_at TEXT NOT NULL,
    PRIMARY KEY (tenant_id, actor_id)
);

CREATE TABLE IF NOT EXISTS meet_auth_scim_groups (
    tenant_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    feature TEXT NOT NULL,
    access_role TEXT NOT NULL CHECK(access_role IN ('reader', 'editor')),
    version INTEGER NOT NULL CHECK(version>0),
    PRIMARY KEY(tenant_id,group_id)
);

CREATE TABLE IF NOT EXISTS meet_auth_scim_members (
    tenant_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    PRIMARY KEY(tenant_id,group_id,actor_id),
    FOREIGN KEY(tenant_id,group_id) REFERENCES meet_auth_scim_groups(tenant_id,group_id)
);
