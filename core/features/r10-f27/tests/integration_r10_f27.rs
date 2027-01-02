use http::{HeaderMap, HeaderValue, Method, StatusCode};
use meet_auth_guard::SigningSecret;
use meet_r10_f27::{build_app, FEATURE_SPEC};
use serde_json::{json, Value};
use sqlx::sqlite::SqlitePoolOptions;

fn auth_headers(api_key: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-api-key",
        HeaderValue::from_str(api_key).expect("valid header"),
    );
    headers
}

#[tokio::test]
async fn isolated_meet_r10_f27_full_crud_alias_security_and_rate_limit() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("sqlite memory pool");
    let secret = SigningSecret::new("9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f")
        .expect("valid test secret");
    let app = build_app(pool.clone(), secret, 24.0, 0.0)
        .await
        .expect("build isolated app");

    let admin_key = app
        .auth
        .issue_api_key(
            "tenant-alpha",
            "actor-admin",
            &["admin"],
            &["R10-F27:meet:read", "R10-F27:meet:write"],
            None,
        )
        .await
        .expect("admin key");
    let readonly_key = app
        .auth
        .issue_api_key(
            "tenant-alpha",
            "actor-viewer",
            &["viewer"],
            &["R10-F27:meet:read"],
            None,
        )
        .await
        .expect("viewer key");
    let beta_key = app
        .auth
        .issue_api_key(
            "tenant-beta",
            "actor-beta",
            &["admin"],
            &["R10-F27:meet:read", "R10-F27:meet:write"],
            None,
        )
        .await
        .expect("beta key");

    let general = app
        .auth
        .issue_api_key(
            "tenant-alpha",
            "general-admin",
            &["admin"],
            &["meet:read", "meet:write"],
            None,
        )
        .await
        .unwrap();
    for method in [Method::GET, Method::POST] {
        let response = app
            .handle_request(
                method,
                FEATURE_SPEC.primary_route,
                &auth_headers(&general.raw_key),
                b"{}",
            )
            .await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
    }

    let mut spoofed = HeaderMap::new();
    for (parts, val) in [
        (&["x", "tenant", "id"][..], "tenant-alpha"),
        (&["x", "actor", "id"][..], "actor-admin"),
        (&["x", "actor", "roles"][..], "admin"),
        (&["x", "actor", "permissions"][..], "R10-F27:meet:write"),
    ] {
        let name =
            http::header::HeaderName::from_bytes(parts.join("-").as_bytes()).expect("valid header");
        spoofed.insert(name, HeaderValue::from_static(val));
    }
    let unauth = app
        .handle_request(Method::GET, FEATURE_SPEC.primary_route, &spoofed, b"")
        .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    let forbidden = app
        .handle_request(
            Method::POST,
            FEATURE_SPEC.primary_route,
            &auth_headers(&readonly_key.raw_key),
            b"{}",
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    let prev_audit_hash = "0".repeat(64);
    let create_payload = json!({
        "idp_protocol": "oidc",
        "scim_group": "eng-admins",
        "mapped_role": "admin",
        "member_ids": ["alice", "bob"],
        "prev_audit_hash": prev_audit_hash
    });
    let mut patch_payload = json!({
        "idp_protocol": "saml2",
        "scim_group": "eng-admins",
        "mapped_role": "admin",
        "member_ids": ["alice", "bob", "carol"],
        "prev_audit_hash": prev_audit_hash
    });
    let create_body = serde_json::to_vec(&create_payload).expect("serialize create");
    let mut headers = auth_headers(&admin_key.raw_key);
    headers.insert(
        "idempotency-key",
        HeaderValue::from_static("idem-meet-r10-f27-001"),
    );

    // Abort after the record and ledger writes. No part of the mutation may survive.
    let trigger = format!("CREATE TRIGGER abort_event BEFORE INSERT ON {}_event_spans BEGIN SELECT RAISE(ABORT, 'forced failure'); END", FEATURE_SPEC.prefix);
    sqlx::query(&trigger).execute(&pool).await.unwrap();
    let aborted = app
        .handle_request(
            Method::POST,
            FEATURE_SPEC.primary_route,
            &headers,
            &create_body,
        )
        .await;
    assert_eq!(aborted.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(app
        .repo
        .list_records("tenant-alpha")
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        app.repo.count_ledger_entries("tenant-alpha").await.unwrap(),
        0
    );
    sqlx::query("DROP TRIGGER abort_event")
        .execute(&pool)
        .await
        .unwrap();

    let (created, concurrent) = tokio::join!(
        app.handle_request(
            Method::POST,
            FEATURE_SPEC.primary_route,
            &headers,
            &create_body
        ),
        app.handle_request(
            Method::POST,
            FEATURE_SPEC.alias_route,
            &headers,
            &create_body
        )
    );
    assert_eq!(concurrent.status, StatusCode::CREATED);
    assert_eq!(concurrent.body, created.body);
    assert_eq!(
        app.repo.count_ledger_entries("tenant-alpha").await.unwrap(),
        1
    );
    let created = app
        .handle_request(
            Method::POST,
            FEATURE_SPEC.primary_route,
            &headers,
            &create_body,
        )
        .await;
    assert_eq!(
        created.status,
        StatusCode::CREATED,
        "POST failed: {}",
        created.body
    );
    assert!(created
        .headers
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .contains("no-store"));

    let replay = app
        .handle_request(
            Method::POST,
            FEATURE_SPEC.primary_route,
            &headers,
            &create_body,
        )
        .await;
    assert_eq!(replay.status, StatusCode::CREATED);
    assert_eq!(replay.body, created.body);

    let created_json: Value = serde_json::from_str(&created.body).expect("parse created");
    let id = created_json["record"]["id"].as_str().expect("record id");

    let list_resp = app
        .handle_request(Method::GET, FEATURE_SPEC.alias_route, &headers, b"")
        .await;
    assert_eq!(list_resp.status, StatusCode::OK);

    let cross = app
        .handle_request(
            Method::GET,
            &format!("{}/{id}", FEATURE_SPEC.primary_route),
            &auth_headers(&beta_key.raw_key),
            b"",
        )
        .await;
    assert_eq!(cross.status, StatusCode::NOT_FOUND);

    let first_hash = created_json["record"]["computed"]["immutable_audit_hash_sha256"].clone();
    let tip: String = sqlx::query_scalar(
        "SELECT entry_hash FROM meet_r10_f27_audit WHERE tenant_id='tenant-alpha'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(first_hash, tip);
    let stale =
        sqlx::query("UPDATE meet_enterprise_scim_sync_f27 SET version=version+1 WHERE id=?")
            .bind(id)
            .execute(&pool)
            .await;
    assert!(stale.is_err());
    patch_payload["prev_audit_hash"] = first_hash;
    let bad_patch =
        serde_json::to_vec(&json!({ "expected_version": 99, "payload": patch_payload }))
            .expect("bad patch");
    let conflict = app
        .handle_request(
            Method::PATCH,
            &format!("{}/{id}", FEATURE_SPEC.primary_route),
            &headers,
            &bad_patch,
        )
        .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);

    let ok_patch = serde_json::to_vec(&json!({ "expected_version": 1, "payload": patch_payload }))
        .expect("ok patch");
    let updated = app
        .handle_request(
            Method::PATCH,
            &format!("{}/{id}", FEATURE_SPEC.alias_route),
            &headers,
            &ok_patch,
        )
        .await;
    assert_eq!(
        updated.status,
        StatusCode::OK,
        "PATCH failed: {}",
        updated.body
    );

    let previous: String = sqlx::query_scalar(
        "SELECT previous_hash FROM meet_r10_f27_audit ORDER BY sequence DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(previous, tip);
    assert!(sqlx::query("DELETE FROM meet_r10_f27_audit")
        .execute(&pool)
        .await
        .is_err());
    assert!(sqlx::query("UPDATE meet_r10_f27_audit SET version=9")
        .execute(&pool)
        .await
        .is_err());
    let sse = app
        .handle_request(
            Method::GET,
            &format!("{}/stream", FEATURE_SPEC.primary_route),
            &headers,
            b"",
        )
        .await;
    assert_eq!(sse.status, StatusCode::OK);
    assert!(sse.body.contains(FEATURE_SPEC.event_type));

    let mut resume = headers.clone();
    let cursor = created_json["cloudevent"]["id"].as_str().unwrap();
    resume.insert("last-event-id", HeaderValue::from_str(cursor).unwrap());
    let stream = format!("{}/stream", FEATURE_SPEC.alias_route);
    let resumed = app.handle_request(Method::GET, &stream, &resume, b"").await;
    assert_eq!(resumed.status, StatusCode::OK);
    assert_eq!(resumed.body.matches("id: ").count(), 1);
    assert!(!resumed.body.contains(cursor));

    let del = app
        .handle_request(
            Method::DELETE,
            &format!("{}/{id}", FEATURE_SPEC.primary_route),
            &headers,
            b"",
        )
        .await;
    assert_eq!(del.status, StatusCode::OK);

    let after = app
        .handle_request(
            Method::GET,
            &format!("{}/{id}", FEATURE_SPEC.primary_route),
            &headers,
            b"",
        )
        .await;
    assert_eq!(after.status, StatusCode::NOT_FOUND);

    let ledger_cnt = app
        .repo
        .count_ledger_entries("tenant-alpha")
        .await
        .expect("ledger count");
    assert_eq!(ledger_cnt, 3);
    let stale = app
        .handle_request(
            Method::POST,
            FEATURE_SPEC.primary_route,
            &headers,
            &create_body,
        )
        .await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(
        app.repo.count_ledger_entries("tenant-alpha").await.unwrap(),
        3
    );
    app.auth.revoke_api_key(&admin_key.id).await.unwrap();
    let revoked = app.handle_request(Method::GET, &stream, &resume, b"").await;
    assert_eq!(revoked.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn admission_is_shared_by_alias_and_primary_but_isolated_by_tenant() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let secret = SigningSecret::new("9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f").unwrap();
    let app = build_app(pool, secret, 1.0, 0.0).await.unwrap();
    let grant = format!("{}:meet:read", FEATURE_SPEC.code);
    for tenant in ["tenant-alpha", "tenant-beta"] {
        let key = app
            .auth
            .issue_api_key(tenant, "reader", &["viewer"], &[grant.as_str()], None)
            .await
            .unwrap();
        let headers = auth_headers(&key.raw_key);
        let first = app
            .handle_request(Method::GET, FEATURE_SPEC.primary_route, &headers, b"")
            .await;
        assert_eq!(first.status, StatusCode::OK);
        let limited = app
            .handle_request(Method::GET, FEATURE_SPEC.alias_route, &headers, b"")
            .await;
        assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            serde_json::from_str::<Value>(&limited.body).unwrap()["error"],
            "rate_limit_exceeded"
        );
        assert_eq!(app.repo.count_ledger_entries(tenant).await.unwrap(), 0);
    }
}

#[path = "../../../meet-ops-server/tests/support/feature_http.rs"]
mod feature_http;

#[tokio::test]
async fn mounted_service_isolates_workspaces_and_preserves_replay_across_restart() {
    let prev_audit_hash = "0".repeat(64);
    let create_payload = json!({
        "idp_protocol": "oidc",
        "scim_group": "eng-admins",
        "mapped_role": "admin",
        "member_ids": ["alice", "bob"],
        "prev_audit_hash": prev_audit_hash
    });
    feature_http::exercise(
        meet_ops_server::Registration {
            spec: FEATURE_SPEC,
            migration: meet_r10_f27::MIGRATION_SQL,
            evaluator: meet_r10_f27::evaluate,
            retain_input: true,
        },
        create_payload,
    )
    .await;
}

#[tokio::test]
async fn scim_disable_is_tenant_local_persistent_and_atomic_with_audit() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let secret = SigningSecret::new(uuid::Uuid::new_v4().to_string()).unwrap();
    let auth = meet_auth_guard::MeetAuthGuard::new(pool.clone(), secret.clone())
        .await
        .unwrap();
    let ordinary = auth
        .issue_api_key("red", "admin", &["admin"], &["R10-F27:meet:write"], None)
        .await
        .unwrap();
    let operator = auth
        .issue_api_key(
            "red",
            "sync",
            &["operator"],
            &["R10-F27:scim:deprovision"],
            None,
        )
        .await
        .unwrap();
    let local = auth
        .issue_api_key("red", "member", &["member"], &["meet:read"], None)
        .await
        .unwrap();
    let foreign = auth
        .issue_api_key("blue", "member", &["member"], &["meet:read"], None)
        .await
        .unwrap();
    let token = auth
        .issue_session_token(
            "red",
            "member",
            &["member"],
            &["meet:read"],
            chrono::Duration::minutes(5),
        )
        .unwrap();
    let mut session = HeaderMap::new();
    session.insert(
        "authorization",
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    assert!(auth
        .deprovision_actor(&auth_headers(&ordinary.raw_key), "member")
        .await
        .is_err());
    let headers = auth_headers(&operator.raw_key);
    sqlx::query("CREATE TRIGGER reject_audit BEFORE INSERT ON meet_auth_audit_events BEGIN SELECT RAISE(ABORT,'audit rejected'); END").execute(&pool).await.unwrap();
    assert!(auth.deprovision_actor(&headers, "member").await.is_err());
    assert!(auth.authenticate_headers(&session).await.is_ok());
    assert!(auth
        .authenticate_headers(&auth_headers(&local.raw_key))
        .await
        .is_ok());
    sqlx::query("DROP TRIGGER reject_audit")
        .execute(&pool)
        .await
        .unwrap();
    auth.deprovision_actor(&headers, "member").await.unwrap();
    auth.deprovision_actor(&headers, "member").await.unwrap();
    let reopened = meet_auth_guard::MeetAuthGuard::new(pool.clone(), secret)
        .await
        .unwrap();
    assert!(reopened.authenticate_headers(&session).await.is_err());
    assert!(reopened
        .authenticate_headers(&auth_headers(&local.raw_key))
        .await
        .is_err());
    assert!(reopened
        .authenticate_headers(&auth_headers(&foreign.raw_key))
        .await
        .is_ok());
    assert!(reopened
        .issue_api_key("red", "member", &["member"], &["meet:read"], None)
        .await
        .is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM meet_auth_audit_events WHERE action='SCIM_DEPROVISION'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
}

#[tokio::test]
async fn scim_patch_checks_connector_and_disables_live_access_over_http() {
    use std::sync::Arc;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    };
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let auth = Arc::new(
        meet_auth_guard::MeetAuthGuard::new(
            pool,
            SigningSecret::new(uuid::Uuid::new_v4().to_string()).unwrap(),
        )
        .await
        .unwrap(),
    );
    let connector = auth
        .issue_api_key(
            "t",
            "connector",
            &["operator"],
            &["R10-F27:scim:deprovision"],
            None,
        )
        .await
        .unwrap();
    let user = auth
        .issue_api_key("t", "member", &["admin"], &["meet:write"], None)
        .await
        .unwrap();
    let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = socket.local_addr().unwrap();
    let app = meet_r10_f27::scim::router(auth.clone());
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let patch = |key: String, body: String| async move {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let request=format!("PATCH /scim/v2/Users/member HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nAuthorization: Bearer {key}\r\nContent-Type: application/scim+json\r\nContent-Length: {}\r\n\r\n{body}",body.len());
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        assert!(!response.contains(&key));
        response
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap()
    };
    let body=json!({"schemas":["urn:ietf:params:scim:api:messages:2.0:PatchOp"],"Operations":[{"op":"Replace","path":"active","value":false}]}).to_string();
    assert_eq!(patch(user.raw_key.clone(), body.clone()).await, 403);
    for malformed in [
        body.replace("false", "true"),
        body.replace("active", "roles"),
        body.replace("Replace", "add"),
        body.replace("PatchOp", "User"),
        body.replace("false", "false,\"tenant\":\"other\""),
    ] {
        assert_eq!(patch(connector.raw_key.clone(), malformed).await, 400);
    }
    assert!(auth
        .authenticate_headers(&auth_headers(&user.raw_key))
        .await
        .is_ok());
    for _ in 0..2 {
        assert_eq!(patch(connector.raw_key.clone(), body.clone()).await, 204);
    }
    assert!(auth
        .authenticate_headers(&auth_headers(&user.raw_key))
        .await
        .is_err());
    auth.revoke_api_key(&connector.id).await.unwrap();
    assert_eq!(patch(connector.raw_key, body).await, 401);
    server.abort();
}
