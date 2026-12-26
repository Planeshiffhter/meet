use http::{HeaderMap, HeaderValue, Method};
use meet_auth_guard::SigningSecret;
use meet_feature_common::{ResilienceStore, SingleFeatureApp, SqliteResilience};
use meet_ops_server::{database, evaluate, pipelines, router, MIGRATION, PIPELINES};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::{path::PathBuf, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use uuid::Uuid;

struct TempDb(PathBuf);
impl TempDb {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("meet-ops-{}.sqlite", Uuid::new_v4())))
    }
}
impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}
fn secret() -> SigningSecret {
    SigningSecret::new(Uuid::new_v4().to_string()).unwrap()
}
async fn open() -> (TempDb, SqlitePool, SingleFeatureApp) {
    let file = TempDb::new();
    let pool = database(&file.0).await.unwrap();
    let app = pipelines(pool.clone(), secret(), None).await.unwrap();
    (file, pool, app)
}
async fn headers(app: &SingleFeatureApp, tenant: &str, actor: &str, write: bool) -> HeaderMap {
    let perms: &[&str] = if write {
        &["meet:read", "meet:write"]
    } else {
        &["meet:read"]
    };
    let key = app
        .auth
        .issue_api_key(tenant, actor, &["member"], perms, None)
        .await
        .unwrap();
    let mut h = HeaderMap::new();
    h.insert("x-api-key", HeaderValue::from_str(&key.raw_key).unwrap());
    h.insert("idempotency-key", HeaderValue::from_static("retry-1"));
    h
}
const CREATE: &[u8] = br#"{"name":"Notes","edges":[["capture","asr"],["asr","review"]]}"#;
const CHANGE: &[u8] = br#"{"name":"Other","edges":[["a","b"]]}"#;
const ROUTE: &str = PIPELINES.primary_route;

#[test]
fn pipeline_rejects_cycles_invalid_names_and_extra_fields() {
    let key = secret();
    for payload in [
        json!({"name":"A","edges":[["a","b"],["b","a"]]}),
        json!({"name":"","edges":[["a","b"]]}),
        json!({"name":"N","edges":[]}),
        json!({"name":"n","edges":[["a","b"]],"extra":1}),
        json!({"name":"N","edges":vec![("a","b");129]}),
    ] {
        assert!(evaluate(&payload, "org", &key, false).is_err());
    }
    let value = serde_json::from_slice(CREATE).unwrap();
    let (plan, sum) = evaluate(&value, "org", &key, true).unwrap();
    assert_eq!(plan["order"], json!(["capture", "asr", "review"]));
    assert_eq!(plan["degraded"], true);
    assert_eq!(sum.len(), 64);
}

#[tokio::test]
async fn migrated_keys_fail_closed_and_ledger_is_append_only() {
    let file = TempDb::new();
    let pool = database(&file.0).await.unwrap();
    sqlx::raw_sql(MIGRATION).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO meet_ops_idempotency_keys VALUES ('a','operations.pipelines','legacy','row',201,'{}','now')").execute(&pool).await.unwrap();
    let app = pipelines(pool.clone(), secret(), None).await.unwrap();
    let mut h = headers(&app, "a", "actor", true).await;
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &h, CREATE)
            .await
            .status,
        201
    );
    h.insert("idempotency-key", HeaderValue::from_static("legacy"));
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &h, CREATE)
            .await
            .status,
        409
    );
    for sql in [
        "UPDATE meet_ops_usage_ledger SET checksum='bad'",
        "DELETE FROM meet_ops_usage_ledger",
        "INSERT OR REPLACE INTO meet_ops_usage_ledger SELECT * FROM meet_ops_usage_ledger",
    ] {
        assert!(sqlx::query(sql).execute(&pool).await.is_err());
    }
    let reopened = pipelines(database(&file.0).await.unwrap(), secret(), None)
        .await
        .unwrap();
    assert_eq!(reopened.repo.count_ledger_entries("a").await.unwrap(), 1);
    assert_eq!(
        reopened.repo.list_records("a").await.unwrap()[0].payload["name"],
        "Notes"
    );
}

#[tokio::test]
async fn retries_are_serialized_and_cannot_cross_actors_or_change_payload() {
    let (_file, pool, app) = open().await;
    let h = headers(&app, "a", "one", true).await;
    let other = headers(&app, "a", "two", true).await;
    let b = headers(&app, "b", "one", true).await;
    let second = pipelines(pool, secret(), None).await.unwrap();
    let (a, c) = tokio::join!(
        app.handle_request(Method::POST, ROUTE, &h, CREATE),
        second.handle_request(Method::POST, PIPELINES.alias_route, &h, CREATE)
    );
    assert_eq!(a.status, 201);
    assert_eq!(a.body, c.body);
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &h, CHANGE)
            .await
            .status,
        409
    );
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &other, CREATE)
            .await
            .status,
        409
    );
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &b, CHANGE)
            .await
            .status,
        201
    );
    assert_eq!(app.repo.count_ledger_entries("a").await.unwrap(), 1);
    let created: Value = serde_json::from_str(&a.body).unwrap();
    let url = format!("{ROUTE}/{}", created["record"]["id"].as_str().unwrap());
    assert_eq!(
        app.handle_request(Method::GET, &url, &b, b"").await.status,
        404
    );
    assert_eq!(
        app.handle_request(Method::DELETE, &url, &h, b"")
            .await
            .status,
        200
    );
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &h, CREATE)
            .await
            .status,
        409
    );
    assert!(app.repo.list_records("a").await.unwrap().is_empty());
}

#[tokio::test]
async fn failed_span_or_cached_response_rolls_back_all_mutations() {
    let (_file, pool, app) = open().await;
    let h = headers(&app, "a", "one", true).await;
    for table in ["event_spans", "idempotency_keys", "usage_ledger"] {
        sqlx::query(&format!("CREATE TRIGGER fail_{table} BEFORE INSERT ON meet_ops_{table} BEGIN SELECT RAISE(ABORT,'injected failure'); END")).execute(&pool).await.unwrap();
        let r = app.handle_request(Method::POST, ROUTE, &h, CREATE).await;
        assert_eq!(r.status, 503);
        assert!(!r.body.contains("injected"));
        assert!(app.repo.list_records("a").await.unwrap().is_empty());
        assert_eq!(app.repo.count_ledger_entries("a").await.unwrap(), 0);
        assert!(app.repo.recent_events("a").await.unwrap().is_empty());
        sqlx::query(&format!("DROP TRIGGER fail_{table}"))
            .execute(&pool)
            .await
            .unwrap();
    }
    let r = app.handle_request(Method::POST, ROUTE, &h, CREATE).await;
    assert_eq!(r.status, 201);
    let id = app.repo.list_records("a").await.unwrap()[0].id.clone();
    sqlx::query("CREATE TRIGGER fail BEFORE INSERT ON meet_ops_event_spans BEGIN SELECT RAISE(ABORT,'failed'); END").execute(&pool).await.unwrap();
    let path = format!("{ROUTE}/{id}");
    let update = br#"{"expected_version":1,"payload":{"name":"edited","edges":[["a","b"]]}}"#;
    for method in [Method::PATCH, Method::DELETE] {
        assert_eq!(
            app.handle_request(method, &path, &h, update).await.status,
            503
        );
        assert_eq!(app.repo.get_record("a", &id).await.unwrap().version, 1);
        assert_eq!(app.repo.count_ledger_entries("a").await.unwrap(), 1);
    }
}

#[tokio::test]
async fn two_connections_share_budget_and_failure_window() {
    let (file, pool, _app) = open().await;
    let first = SqliteResilience::new(pool, "A", 1., 0.);
    let second = SqliteResilience::new(database(&file.0).await.unwrap(), "A", 1., 0.);
    let (a, b) = tokio::join!(first.acquire("t"), second.acquire("t"));
    assert_ne!(a.unwrap().allowed, b.unwrap().allowed);
    for _ in 0..5 {
        first.outcome("t", false).await.unwrap();
    }
    assert!(second.acquire("t").await.unwrap().degraded);
    let fresh = second.acquire("other").await.unwrap();
    assert!(fresh.allowed && !fresh.degraded);
}

#[tokio::test]
async fn replay_is_tenant_scoped_and_ordered_across_pages() {
    let (_file, _pool, app) = open().await;
    let mut h = headers(&app, "a", "one", true).await;
    h.remove("idempotency-key");
    for _ in 0..28 {
        assert_eq!(
            app.handle_request(Method::POST, ROUTE, &h, CREATE)
                .await
                .status,
            201
        );
    }
    let page = app.repo.events_after("a", Some("")).await.unwrap();
    assert_eq!(page.len(), 25);
    let cursor = &page.last().unwrap().id;
    assert_eq!(
        app.repo
            .events_after("a", Some(cursor))
            .await
            .unwrap()
            .len(),
        3
    );
    assert!(app.repo.events_after("b", Some(cursor)).await.is_err());
    assert_ne!(page[0].id, page[1].id);
    assert!(!page[0].to_sse_frame().contains("Notes"));
}

async fn read_until(socket: &mut TcpStream, needle: &str) -> String {
    timeout(Duration::from_secs(8), async {
        let mut text = String::new();
        while !text.contains(needle) {
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            assert!(n > 0, "premature EOF");
            text.push_str(&String::from_utf8_lossy(&buf[..n]));
            assert!(text.len() < 65536);
        }
        text
    })
    .await
    .expect("timed out waiting for HTTP frame")
}

#[tokio::test]
async fn live_http_stream_delivers_after_connect_and_denies_unauthorized_writes() {
    let (_file, _pool, app) = open().await;
    let h = headers(&app, "a", "editor", true).await;
    let viewer = headers(&app, "a", "viewer", false).await;
    let addr = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = addr.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(addr, router(app)).await.unwrap() });
    let mut stream = TcpStream::connect(local).await.unwrap();
    stream
        .write_all(
            format!(
                "GET {ROUTE}/stream HTTP/1.1\r\nHost: {local}\r\nX-API-Key: {}\r\n\r\n",
                h["x-api-key"].to_str().unwrap()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let first = read_until(&mut stream, ": connected").await;
    assert!(first.starts_with("HTTP/1.1 200"));
    assert!(first.contains("text/event-stream"));
    for (key, status) in [
        ("invalid", 401),
        (viewer["x-api-key"].to_str().unwrap(), 403),
        (h["x-api-key"].to_str().unwrap(), 201),
    ] {
        let mut socket = TcpStream::connect(local).await.unwrap();
        socket.write_all(format!("POST {} HTTP/1.1\r\nHost: {local}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-API-Key: {key}\r\n\r\n",PIPELINES.alias_route,CREATE.len()).as_bytes()).await.unwrap();
        socket.write_all(CREATE).await.unwrap();
        let result = read_until(&mut socket, "\r\n\r\n").await;
        assert!(result.starts_with(&format!("HTTP/1.1 {status}")));
        assert!(result.contains("no-store"));
    }
    let event = read_until(&mut stream, "data: ").await;
    assert!(event.contains(PIPELINES.event_type));
    assert!(!event.contains("Notes"));
    server.abort();
}

#[tokio::test]
async fn exhausted_budget_denies_the_write_and_refills_without_affecting_other_tenants() {
    let (_file, pool, app) = open().await;
    let app = app.with_resilience(std::sync::Arc::new(SqliteResilience::new(
        pool.clone(),
        PIPELINES.code,
        1.,
        0.001,
    )));
    let a = headers(&app, "a", "editor", true).await;
    let b = headers(&app, "b", "editor", true).await;
    assert_eq!(
        app.handle_request(Method::GET, ROUTE, &a, b"").await.status,
        200
    );
    let denied = app
        .handle_request(Method::POST, PIPELINES.alias_route, &a, CREATE)
        .await;
    assert_eq!(denied.status, 429);
    assert_eq!(app.repo.count_ledger_entries("a").await.unwrap(), 0);
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &b, CREATE)
            .await
            .status,
        201
    );
    // Advance elapsed time in the persistent store without depending on the test runner clock.
    let updated =
        sqlx::query("UPDATE meet_resilience SET updated=updated-1000001 WHERE tenant='a'")
            .execute(&pool)
            .await
            .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &a, CREATE)
            .await
            .status,
        201
    );
    assert_eq!(app.repo.count_ledger_entries("a").await.unwrap(), 1);
}

#[tokio::test]
async fn stream_rejects_ambiguous_cursors_and_resumes_after_exactly_the_requested_event() {
    let (_file, _pool, app) = open().await;
    let mut h = headers(&app, "a", "one", true).await;
    for id in ["first", "second"] {
        h.insert("idempotency-key", HeaderValue::from_static(id));
        assert_eq!(
            app.handle_request(Method::POST, ROUTE, &h, CREATE)
                .await
                .status,
            201
        );
    }
    let events = app.repo.recent_events("a").await.unwrap();
    assert_eq!(events.len(), 2);
    let route = format!("{ROUTE}/stream");
    h.insert(
        "last-event-id",
        HeaderValue::from_str(&events[0].id).unwrap(),
    );
    let data = app.handle_request(Method::GET, &route, &h, b"").await;
    assert_eq!(data.status, 200);
    assert_eq!(data.body, events[1].to_sse_frame());
    h.append(
        "last-event-id",
        HeaderValue::from_str(&events[1].id).unwrap(),
    );
    assert_eq!(
        app.handle_request(Method::GET, &route, &h, b"")
            .await
            .status,
        400
    );
    h.insert("last-event-id", HeaderValue::from_static("missing"));
    assert_eq!(
        app.handle_request(Method::GET, &route, &h, b"")
            .await
            .status,
        409
    );
}

#[tokio::test]
async fn revocation_stops_an_existing_stream_and_rejects_unknown_key_ids() {
    let (_file, _pool, app) = open().await;
    let auth = app.auth.clone();
    let key = auth
        .issue_api_key("a", "operator", &["reader"], &["meet:read"], None)
        .await
        .unwrap();
    assert!(auth
        .revoke_api_key(&Uuid::new_v4().to_string())
        .await
        .is_err());
    let addr = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = addr.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(addr, router(app)).await.unwrap() });
    let mut stream = TcpStream::connect(local).await.unwrap();
    stream.write_all(format!("GET {ROUTE}/stream HTTP/1.1\r\nHost: {local}\r\nConnection: close\r\nX-API-Key: {}\r\n\r\n",key.raw_key).as_bytes()).await.unwrap();
    let first = read_until(&mut stream, ": connected").await;
    assert!(first.starts_with("HTTP/1.1 200"));
    auth.revoke_api_key(&key.id).await.unwrap();
    auth.revoke_api_key(&key.id).await.unwrap();
    let mut end = String::new();
    timeout(Duration::from_secs(10), stream.read_to_string(&mut end))
        .await
        .expect("revocation must close an idle stream")
        .unwrap();
    assert!(!end.contains("data: "));
    assert!(end.ends_with("0\r\n\r\n"));
    server.abort();
}

#[test]
fn service_rejects_nonpersistent_databases_and_conflicting_key_sources() {
    for path in ["", ":memory:", "file:temp?mode=memory"] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_meet-ops-server"))
            .env_clear()
            .env("MEET_OPS_DB", path)
            .env("MEET_SIGNING_SECRET", Uuid::new_v4().to_string())
            .args(["issue", "tenant", "actor", "reader"])
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains("persistent file"));
    }
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_meet-ops-server"))
        .env_clear()
        .env("MEET_SIGNING_SECRET", Uuid::new_v4().to_string())
        .env("MEET_SIGNING_SECRET_KEYCHAIN", "duplicate")
        .args(["issue", "tenant", "actor", "reader"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("exactly one"));
}

#[tokio::test]
async fn event_identity_and_replay_rows_survive_replacement_attempts() {
    let (_file, pool, app) = open().await;
    let h = headers(&app, "team", "author", true).await;
    assert_eq!(
        app.handle_request(Method::POST, ROUTE, &h, CREATE)
            .await
            .status,
        201
    );
    let before = app.repo.recent_events("team").await.unwrap();
    assert_eq!(before.len(), 1);
    let mut writer = pool.acquire().await.unwrap();
    sqlx::query("PRAGMA recursive_triggers = OFF")
        .execute(&mut *writer)
        .await
        .unwrap();
    for command in [
        "INSERT OR REPLACE INTO meet_ops_usage_ledger SELECT 'alternate',tenant_id,actor_id,feature_code,record_id,operation,cloudevent_id,cloudevent_type,checksum,created_at FROM meet_ops_usage_ledger",
        "UPDATE meet_ops_event_spans SET envelope_json = '{}'",
        "DELETE FROM meet_ops_event_spans",
        "INSERT OR REPLACE INTO meet_ops_event_spans SELECT * FROM meet_ops_event_spans",
    ] {
        let result=sqlx::query(command).execute(&mut *writer).await;
        assert!(result.is_err(),"accepted a change to committed event history: {command}");
    }
    drop(writer);
    assert_eq!(app.repo.count_ledger_entries("team").await.unwrap(), 1);
    let after = app.repo.recent_events("team").await.unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(before[0].to_sse_frame(), after[0].to_sse_frame());
}

#[tokio::test]
async fn registry_checks_grants_aliases_storage_and_conflicts() {
    use meet_ops_server::{compose, Registration};
    let (_file, pool, app) = open().await;
    let root_auth = app.auth.clone();
    let restricted = meet_feature_common::FeatureSpec {
        code: "reports",
        primary_route: "/api/v2/meet/reports",
        alias_route: "/api/v2/meet/reports-v1",
        table_name: "reports_pipelines",
        prefix: "reports",
        event_type: "reports.created.v1",
    };
    let migration = Box::leak(MIGRATION.replace("meet_ops", "reports").into_boxed_str());
    let register = |spec| Registration {
        spec,
        migration,
        evaluator: evaluate,
        retain_input: false,
    };
    for spec in [
        PIPELINES,
        meet_feature_common::FeatureSpec {
            alias_route: ROUTE,
            ..restricted
        },
        meet_feature_common::FeatureSpec {
            alias_route: "/api/v2/meet/reports/stream",
            ..restricted
        },
    ] {
        let other = pipelines(pool.clone(), secret(), None).await.unwrap();
        assert!(compose(pool.clone(), other, &[register(spec)])
            .await
            .is_err());
    }
    let api = compose(pool.clone(), app, &[register(restricted)])
        .await
        .unwrap();
    let addr = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = addr.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(addr, api).await.unwrap() });
    for (perms, expected) in [
        (vec!["meet:write", "*"], 403),
        (vec!["reports:meet:read"], 403),
        (vec!["reports:meet:write"], 201),
    ] {
        let issued = root_auth
            .issue_api_key("t", "op", &["member"], &perms, None)
            .await
            .unwrap();
        let mut socket = TcpStream::connect(local).await.unwrap();
        socket.write_all(format!("POST {} HTTP/1.1\r\nHost: {local}\r\nX-API-Key: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",restricted.alias_route,issued.raw_key,CREATE.len()).as_bytes()).await.unwrap();
        socket.write_all(CREATE).await.unwrap();
        let response = read_until(&mut socket, "\r\n\r\n").await;
        assert!(response.starts_with(&format!("HTTP/1.1 {expected}")));
    }
    let bodies: Vec<String> = sqlx::query_scalar("SELECT payload_json FROM reports_pipelines")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(bodies, vec!["null"]);
    server.abort();
}
