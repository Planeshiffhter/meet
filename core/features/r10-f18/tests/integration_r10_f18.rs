use http::{HeaderMap, HeaderValue, Method, StatusCode};
use meet_auth_guard::SigningSecret;
use meet_r10_f18::{build_app, FEATURE_SPEC};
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
async fn isolated_meet_r10_f18_full_crud_alias_security_and_rate_limit() {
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
            &[
                "R10-F18:room:board-meeting-q4",
                "R10-F18:meet:read",
                "R10-F18:meet:write",
            ],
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
            &["R10-F18:room:board-meeting-q4", "R10-F18:meet:read"],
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
            &[
                "R10-F18:room:board-meeting-q4",
                "R10-F18:meet:read",
                "R10-F18:meet:write",
            ],
            None,
        )
        .await
        .expect("beta key");

    let device = app
        .auth
        .authenticate_headers(&auth_headers(&admin_key.raw_key))
        .await
        .unwrap();
    let (partition, _) = app.storage_partition(&device).unwrap();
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
        (&["x", "actor", "permissions"][..], "R10-F18:meet:write"),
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

    let canary = "local-only-private-vault-canary";
    let client_key =
        SigningSecret::new("8f43215239acef299df016aef0bbeb300c6d702725ce003a").unwrap();
    let seal = |text: &str| {
        let ciphertext = meet_auth_guard::encrypt_aes256_gcm(
            &client_key,
            "meet.f18.zk_e2ee_vault.v1",
            b"tenant-alpha|board-meeting-q4",
            text.as_bytes(),
        )
        .unwrap();
        json!({
            "vault_scope": "board-meeting-q4",
            "client_key_commitment_sha256": meet_feature_common::sha256_hex(client_key.as_bytes()),
            "sealed_envelope_aes256_gcm": ciphertext
        })
    };
    let create_payload = seal(canary);
    let patch_payload = seal("replacement");
    let mut leaked = create_payload.clone();
    leaked["sensitive_payload"] = json!(canary);
    let denied = app
        .handle_request(
            Method::POST,
            FEATURE_SPEC.primary_route,
            &auth_headers(&admin_key.raw_key),
            &serde_json::to_vec(&leaked).unwrap(),
        )
        .await;
    assert_eq!(denied.status, StatusCode::BAD_REQUEST);
    assert!(!denied.body.contains(canary));
    assert_eq!(app.repo.count_ledger_entries(&partition).await.unwrap(), 0);
    let create_body = serde_json::to_vec(&create_payload).expect("serialize create");
    let mut headers = auth_headers(&admin_key.raw_key);
    headers.insert(
        "idempotency-key",
        HeaderValue::from_static("idem-meet-r10-f18-001"),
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
    assert!(app.repo.list_records(&partition).await.unwrap().is_empty());
    assert_eq!(app.repo.count_ledger_entries(&partition).await.unwrap(), 0);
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
    assert_eq!(app.repo.count_ledger_entries(&partition).await.unwrap(), 1);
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
    assert!(created_json["record"]["payload"].is_null());
    assert_eq!(created_json["record"]["computed"], create_payload);
    assert!(!created.body.contains(canary));
    let cached: String =
        sqlx::query_scalar("SELECT response_json FROM meet_r10_f18_idempotency_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!cached.contains(canary));
    let id = created_json["record"]["id"].as_str().expect("record id");

    for grants in [
        vec!["R10-F18:meet:read"],
        vec![
            "R10-F18:meet:read",
            "R10-F18:room:other",
            "R10-F18:room:board-meeting-q4",
        ],
    ] {
        let key = app
            .auth
            .issue_api_key("tenant-alpha", "unscoped", &["owner"], &grants, None)
            .await
            .unwrap();
        let denied = app
            .handle_request(
                Method::GET,
                FEATURE_SPEC.alias_route,
                &auth_headers(&key.raw_key),
                b"",
            )
            .await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
    }
    let other_device = app
        .auth
        .issue_api_key(
            "tenant-alpha",
            "actor-admin",
            &["admin"],
            &[
                "R10-F18:meet:read",
                "R10-F18:meet:write",
                "R10-F18:room:other",
            ],
            None,
        )
        .await
        .unwrap();
    let other = auth_headers(&other_device.raw_key);
    let route = format!("{}/{id}", FEATURE_SPEC.alias_route);
    for method in [Method::GET, Method::DELETE] {
        assert_eq!(
            app.handle_request(method, &route, &other, b"").await.status,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        app.handle_request(Method::POST, FEATURE_SPEC.alias_route, &other, &create_body)
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let replay = app
        .handle_request(
            Method::GET,
            &format!("{}/stream", FEATURE_SPEC.alias_route),
            &other,
            b"",
        )
        .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert!(replay.body.is_empty());
    let listing = app
        .handle_request(Method::GET, FEATURE_SPEC.alias_route, &other, b"")
        .await;
    assert_eq!(
        serde_json::from_str::<Value>(&listing.body).unwrap()["items"],
        json!([])
    );
    app.auth.revoke_api_key(&other_device.id).await.unwrap();
    assert_eq!(
        app.handle_request(Method::GET, FEATURE_SPEC.alias_route, &other, b"")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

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

    for (field, value) in [
        ("vault_scope", "other-room".to_owned()),
        ("client_key_commitment_sha256", "0".repeat(64)),
    ] {
        let mut relabeled = patch_payload.clone();
        relabeled[field] = json!(value);
        let change = json!({"expected_version": 1, "payload": relabeled}).to_string();
        let rejected = app
            .handle_request(
                Method::PATCH,
                &format!("{}/{id}", FEATURE_SPEC.primary_route),
                &headers,
                change.as_bytes(),
            )
            .await;
        assert_ne!(rejected.status, StatusCode::OK);
        assert_eq!(app.repo.count_ledger_entries(&partition).await.unwrap(), 1);
        assert_eq!(
            app.repo.get_record(&partition, id).await.unwrap().computed,
            create_payload
        );
    }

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
        .count_ledger_entries(&partition)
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
    assert_eq!(app.repo.count_ledger_entries(&partition).await.unwrap(), 3);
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
            .issue_api_key(
                tenant,
                "reader",
                &["viewer"],
                &[grant.as_str(), "R10-F18:room:test"],
                None,
            )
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
    // Generated by the actual Web Crypto client and opened by its Bun regression.
    let mut create_payload: Value =
        serde_json::from_str(include_str!("fixtures/browser.json")).unwrap();
    create_payload["client_key_commitment_sha256"] =
        json!(meet_feature_common::sha256_hex(&[0x9c; 32]));
    feature_http::exercise(
        meet_ops_server::Registration {
            spec: FEATURE_SPEC,
            migration: meet_r10_f18::MIGRATION_SQL,
            evaluator: meet_r10_f18::evaluate,
            retain_input: false,
        },
        create_payload,
    )
    .await;
}
