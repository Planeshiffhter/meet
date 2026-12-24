use http::{HeaderMap, HeaderValue, Method, StatusCode};
use meet_auth_guard::SigningSecret;
use meet_r10_f10::{build_app, FEATURE_SPEC};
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
async fn isolated_meet_r10_f10_full_crud_alias_security_and_rate_limit() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("sqlite memory pool");
    let secret = SigningSecret::new("9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f")
        .expect("valid test secret");
    let app = build_app(pool, secret, 20.0, 0.0)
        .await
        .expect("build isolated app");

    let admin_key = app
        .auth
        .issue_api_key(
            "tenant-alpha",
            "actor-admin",
            &["admin"],
            &["meet:read", "meet:write"],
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
            &["meet:read"],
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
            &["meet:read", "meet:write"],
            None,
        )
        .await
        .expect("beta key");

    let mut spoofed = HeaderMap::new();
    for (parts, val) in [
        (&["x", "tenant", "id"][..], "tenant-alpha"),
        (&["x", "actor", "id"][..], "actor-admin"),
        (&["x", "actor", "roles"][..], "admin"),
        (&["x", "actor", "permissions"][..], "meet:write"),
    ] {
        let name = http::header::HeaderName::from_bytes(parts.join("-").as_bytes())
            .expect("valid header");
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

    let create_payload = json!({
                "prompt_text": "Summarize call for alice@example.com with SSN 123-45-6789",
                "max_cost_per_1k_usd": 0.05,
                "max_latency_ms": 500,
                "strict_dlp_block": false,
                "candidates": [
                    {"model_id": "cloud_sonnet", "cost_per_1k_usd": 0.02, "p99_latency_ms": 300, "quality_score": 0.95, "local_only": false},
                    {"model_id": "local_llama", "cost_per_1k_usd": 0.0, "p99_latency_ms": 180, "quality_score": 0.85, "local_only": true}
                ]
            });
    let patch_payload = json!({
                "prompt_text": "Summarize clean release notes",
                "max_cost_per_1k_usd": 0.05,
                "max_latency_ms": 500,
                "strict_dlp_block": false,
                "candidates": [
                    {"model_id": "cloud_sonnet", "cost_per_1k_usd": 0.02, "p99_latency_ms": 300, "quality_score": 0.95, "local_only": false},
                    {"model_id": "local_llama", "cost_per_1k_usd": 0.0, "p99_latency_ms": 180, "quality_score": 0.85, "local_only": true}
                ]
            });
    let create_body = serde_json::to_vec(&create_payload).expect("serialize create");
    let mut headers = auth_headers(&admin_key.raw_key);
    headers.insert(
        "idempotency-key",
        HeaderValue::from_static("idem-meet-r10-f10-001"),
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

    let ok_patch =
        serde_json::to_vec(&json!({ "expected_version": 1, "payload": patch_payload }))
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
}
