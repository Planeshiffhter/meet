use http::{HeaderMap, HeaderValue};
use meet_auth_guard::{directory::connector_permission, MeetAuthGuard, SigningSecret};
use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;
use std::{net::SocketAddr, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn patch(addr: SocketAddr, key: &str, group: &str, version: i64, ids: &[&str]) -> u16 {
    let values = ids.iter().map(|id| json!({"value":id})).collect::<Vec<_>>();
    let body = json!({"schemas":["urn:ietf:params:scim:api:messages:2.0:PatchOp"],
        "Operations":[{"op":"Replace","path":"members","value":values}]})
    .to_string();
    let mut socket = TcpStream::connect(addr).await.unwrap();
    let req=format!("PATCH /scim/v2/Groups/{group} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {key}\r\nIf-Match: \"{version}\"\r\nContent-Type: application/scim+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
    socket.write_all(req.as_bytes()).await.unwrap();
    let mut reply = String::new();
    socket.read_to_string(&mut reply).await.unwrap();
    assert!(!reply.contains(key));
    let status = reply.split_whitespace().nth(1).unwrap().parse().unwrap();
    if status == 204 {
        assert!(reply
            .to_ascii_lowercase()
            .contains(&format!("etag: \"{}\"", version + 1)));
    }
    status
}

async fn member(auth: &MeetAuthGuard, tenant: &str) -> HeaderMap {
    let key = auth
        .issue_api_key(
            tenant,
            "reader-one",
            &["directory-member"],
            &["R10-F27:member:finance"],
            None,
        )
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert("x-api-key", HeaderValue::from_str(&key.raw_key).unwrap());
    headers
}

#[tokio::test]
async fn live_group_access_fails_closed_on_removal_and_rolls_back_with_audit() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let secret = SigningSecret::new(uuid::Uuid::new_v4().to_string()).unwrap();
    let auth = Arc::new(
        MeetAuthGuard::new(pool.clone(), secret.clone())
            .await
            .unwrap(),
    );
    let grant = connector_permission("finance", "R10-F41", "reader").unwrap();
    for feature in ["R10-F18", "R10-F27", "R10-F01:meet:write", "*"] {
        assert!(connector_permission("finance", feature, "editor").is_err());
    }
    assert!(connector_permission("finance", "R10-F41", "owner").is_err());
    let connector = auth
        .issue_api_key("red", "connector", &["operator"], &[&grant], None)
        .await
        .unwrap();
    let key = &connector.raw_key;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = meet_r10_f27::scim::router(auth.clone());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let red = member(&auth, "red").await;
    let blue = member(&auth, "blue").await;
    let users = ["reader-one", "reader-two"];
    assert!(auth.authenticate_headers(&red).await.is_err());
    assert_eq!(patch(addr, key, "wrong", 0, &users).await, 403);
    assert_eq!(patch(addr, key, "finance", 0, &["connector"]).await, 403);
    assert_eq!(patch(addr, key, "finance", 0, &users).await, 204);
    let actor = auth.authenticate_headers(&red).await.unwrap();
    assert_eq!(actor.permissions, ["R10-F41:meet:read"]);
    assert!(auth.authorize(&actor, "red", "R10-F41:meet:write").is_err());
    assert!(auth.authenticate_headers(&blue).await.is_err());
    assert_eq!(patch(addr, key, "finance", 0, &[]).await, 412);
    sqlx::query("CREATE TRIGGER stop_sync BEFORE INSERT ON meet_auth_audit_events BEGIN SELECT RAISE(ABORT,'reject audit'); END").execute(&pool).await.unwrap();
    assert_eq!(patch(addr, key, "finance", 1, &[]).await, 500);
    assert!(auth.authenticate_headers(&red).await.is_ok());
    sqlx::query("DROP TRIGGER stop_sync")
        .execute(&pool)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        patch(addr, key, "finance", 1, &[]),
        patch(addr, key, "finance", 1, &[])
    );
    assert!(matches!((a, b), (204, 412) | (412, 204)));
    assert!(auth.authenticate_headers(&red).await.is_err());
    assert_eq!(patch(addr, key, "finance", 2, &users).await, 204);
    let reopened = MeetAuthGuard::new(pool.clone(), secret).await.unwrap();
    assert!(reopened.authenticate_headers(&red).await.is_err());
    assert!(reopened
        .authenticate_headers(&member(&reopened, "red").await)
        .await
        .is_ok());
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM meet_auth_audit_events WHERE action='SCIM_GROUP_REPLACE'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits, 3);
    auth.revoke_api_key(&connector.id).await.unwrap();
    assert_eq!(patch(addr, key, "finance", 3, &[]).await, 401);
    server.abort();
}
