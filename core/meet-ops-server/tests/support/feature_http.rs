//! Exercise the real registration, TCP transport and a persistent SQLite database.
use meet_auth_guard::SigningSecret;
use meet_ops_server::{compose, database, pipelines, Registration};
use serde_json::Value;
use sqlx::SqlitePool;
use std::{net::SocketAddr, path::PathBuf, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};
use uuid::Uuid;

struct Database(PathBuf);
impl Drop for Database {
    fn drop(&mut self) {
        for suffix in ["", "-shm", "-wal"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

struct Server {
    address: SocketAddr,
    pool: SqlitePool,
    task: JoinHandle<()>,
}

impl Server {
    async fn start(db: &Database, secret: &SigningSecret, registration: &Registration) -> Self {
        let pool = database(&db.0).await.unwrap();
        let root = pipelines(pool.clone(), secret.clone(), None).await.unwrap();
        let router = compose(pool.clone(), root, std::slice::from_ref(registration))
            .await
            .unwrap();
        let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = socket.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
        Self {
            address,
            pool,
            task,
        }
    }

    async fn stop(self) {
        self.task.abort();
        assert!(self.task.await.unwrap_err().is_cancelled());
        self.pool.close().await;
    }

    async fn request(&self, route: &str, key: &str, body: Option<&str>, status: u16) -> Value {
        let mut socket = TcpStream::connect(self.address).await.unwrap();
        let method = if body.is_some() { "POST" } else { "GET" };
        let payload = body.unwrap_or_default();
        let request = format!(
            "{method} {route} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nX-API-Key: {key}\r\nContent-Type: application/json\r\nIdempotency-Key: mounted-retry\r\nContent-Length: {}\r\n\r\n{payload}",
            self.address, payload.len()
        );
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut reply = String::new();
        socket
            .take(1_048_576)
            .read_to_string(&mut reply)
            .await
            .unwrap();
        let (headers, json) = reply.split_once("\r\n\r\n").expect("HTTP response");
        assert_eq!(
            headers
                .split_whitespace()
                .nth(1)
                .unwrap()
                .parse::<u16>()
                .unwrap(),
            status,
            "{route}"
        );
        serde_json::from_str(json).expect("JSON response")
    }

    async fn replay_event(&self, route: &str, key: &str, id: &str) {
        let mut socket = TcpStream::connect(self.address).await.unwrap();
        let request = format!(
            "GET {route}/stream HTTP/1.1\r\nHost: {}\r\nX-API-Key: {key}\r\n\r\n",
            self.address
        );
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut lines = BufReader::new(socket).lines();
        assert!(lines
            .next_line()
            .await
            .unwrap()
            .unwrap()
            .starts_with("HTTP/1.1 200 "));
        for _ in 0..40 {
            let line = lines
                .next_line()
                .await
                .unwrap()
                .expect("stream ended before first event");
            if let Some(actual) = line.strip_prefix("id: ") {
                assert_eq!(actual, id);
                return;
            }
        }
        panic!("missing event id on resumed stream");
    }
}

pub async fn exercise(registration: Registration, payload: Value) {
    timeout(Duration::from_secs(20), async {
        let db =
            Database(std::env::temp_dir().join(format!("meet-http-{}.sqlite", Uuid::new_v4())));
        let secret = SigningSecret::new(Uuid::new_v4().to_string()).unwrap();
        let spec = registration.spec;
        let api = Server::start(&db, &secret, &registration).await;
        let auth = meet_auth_guard::MeetAuthGuard::new(api.pool.clone(), secret.clone())
            .await
            .unwrap();
        let read = format!("{}:meet:read", spec.code);
        let write = format!("{}:meet:write", spec.code);
        let mut viewer_grants = vec![read.as_str()];
        let room;
        if spec.code == "R10-F18" {
            room = format!("R10-F18:room:{}", payload["vault_scope"].as_str().unwrap());
            viewer_grants.push(room.as_str());
        }
        let mut editor = viewer_grants.clone();
        editor.push(write.as_str());
        let grants = editor.as_slice();
        let owner = auth
            .issue_api_key("tenant-alpha", "writer", &["editor"], grants, None)
            .await
            .unwrap();
        let viewer = auth
            .issue_api_key("tenant-alpha", "viewer", &["reader"], &viewer_grants, None)
            .await
            .unwrap();
        let foreign = auth
            .issue_api_key("tenant-beta", "writer", &["editor"], grants, None)
            .await
            .unwrap();
        let body = payload.to_string();
        api.request(spec.primary_route, &viewer.raw_key, Some(&body), 403)
            .await;
        let receipt = api
            .request(spec.primary_route, &owner.raw_key, Some(&body), 201)
            .await;
        let id = receipt["record"]["id"].as_str().unwrap();
        let event = receipt["cloudevent"]["id"].as_str().unwrap();
        let record = format!("{}/{id}", spec.alias_route);
        api.request(&record, &foreign.raw_key, None, 404).await;
        let other = api
            .request(spec.alias_route, &foreign.raw_key, None, 200)
            .await;
        assert!(other["items"].as_array().unwrap().is_empty());
        if !registration.retain_input {
            assert!(receipt["record"]["payload"].is_null());
        }
        auth.revoke_api_key(&viewer.id).await.unwrap();
        drop(auth);
        api.stop().await;

        let reopened = Server::start(&db, &secret, &registration).await;
        reopened.request(&record, &viewer.raw_key, None, 401).await;
        reopened.request(&record, &foreign.raw_key, None, 404).await;
        let replay = reopened
            .request(spec.alias_route, &owner.raw_key, Some(&body), 201)
            .await;
        assert_eq!(replay, receipt);
        let result = reopened
            .request(spec.primary_route, &owner.raw_key, None, 200)
            .await;
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["id"], id);
        reopened
            .replay_event(spec.primary_route, &owner.raw_key, event)
            .await;
        let count: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM {}_usage_ledger",
            spec.prefix
        ))
        .fetch_one(&reopened.pool)
        .await
        .unwrap();
        assert_eq!(count, 1);
        reopened.stop().await;
    })
    .await
    .expect("mounted service must finish within its deadline");
}
