use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::{to_bytes, Body};
use axum::http::{Method, Request, Response, StatusCode};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

use super::http::{constant_time_token_eq, storage_error};
use super::{router, serve, ApiToken};

static NEXT_FILE_ID: AtomicU64 = AtomicU64::new(0);
const API_TOKEN: &str = "test-only-token-with-at-least-32-bytes";

struct TestDatabase(PathBuf);

impl TestDatabase {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("re-load-api-{}-{id}.db", std::process::id())))
    }

    fn create(&self) -> crate::Database {
        crate::Database::create_encrypted(&self.0, "correct horse battery staple").unwrap()
    }
}

impl Drop for TestDatabase {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

async fn call(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: &str,
) -> Response<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    app.clone()
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn api_requires_bearer_auth_for_database_routes() {
    let file = TestDatabase::new();
    let app = router(file.create(), ApiToken::new(API_TOKEN).unwrap());

    let no_token = call(&app, Method::GET, "/v1/records/key", None, "").await;
    assert_eq!(no_token.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        no_token.headers().get("www-authenticate").unwrap(),
        "Bearer"
    );

    let wrong_token = call(
        &app,
        Method::GET,
        "/v1/records/key",
        Some("incorrect-token-with-at-least-32-bytes"),
        "",
    )
    .await;
    assert_eq!(wrong_token.status(), StatusCode::UNAUTHORIZED);

    let health = call(&app, Method::GET, "/health", None, "").await;
    assert_eq!(health.status(), StatusCode::OK);

    let live = call(&app, Method::GET, "/health/live", None, "").await;
    assert_eq!(live.status(), StatusCode::OK);

    let ready = call(&app, Method::GET, "/health/ready", None, "").await;
    assert_eq!(ready.status(), StatusCode::OK);

    let missing = call(&app, Method::GET, "/not-a-route", None, "").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let missing_body = to_bytes(missing.into_body(), 1024).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&missing_body).unwrap()["error"],
        "not_found"
    );

    let wrong_method = call(&app, Method::POST, "/health", None, "").await;
    assert_eq!(wrong_method.status(), StatusCode::METHOD_NOT_ALLOWED);
    let wrong_method_body = to_bytes(wrong_method.into_body(), 1024).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&wrong_method_body).unwrap()["error"],
        "method_not_allowed"
    );
}

#[tokio::test]
async fn api_serves_http_over_a_loopback_listener() {
    let file = TestDatabase::new();
    let app = router(file.create(), ApiToken::new(API_TOKEN).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await });

    let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
    client
        .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = Vec::new();
    client.read_to_end(&mut response).await.unwrap();
    let response = String::from_utf8(response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    assert!(response.ends_with("ok"));

    server.abort();
}

#[tokio::test]
async fn api_put_get_scan_and_delete_use_the_existing_database() {
    let file = TestDatabase::new();
    let app = router(file.create(), ApiToken::new(API_TOKEN).unwrap());

    let put = call(
        &app,
        Method::PUT,
        "/v1/records",
        Some(API_TOKEN),
        r#"{"key":"users:1","value_base64":"eyJuYW1lIjoiZGVtbyJ9"}"#,
    )
    .await;
    assert_eq!(put.status(), StatusCode::NO_CONTENT);

    let get = call(
        &app,
        Method::GET,
        "/v1/records/users%3A1",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(get.status(), StatusCode::OK);
    let body = to_bytes(get.into_body(), 1024).await.unwrap();
    let response: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(response["key"], "users:1");
    assert_eq!(response["value_base64"], "eyJuYW1lIjoiZGVtbyJ9");

    let scan = call(
        &app,
        Method::GET,
        "/v1/records?prefix=users%3A&limit=10",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(scan.status(), StatusCode::OK);
    let body = to_bytes(scan.into_body(), 1024).await.unwrap();
    let rows: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);

    let delete = call(
        &app,
        Method::DELETE,
        "/v1/records/users%3A1",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);

    let get_missing = call(
        &app,
        Method::GET,
        "/v1/records/users%3A1",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(get_missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn api_rejects_invalid_values_limits_and_non_loopback_binding() {
    let file = TestDatabase::new();
    let other_file = TestDatabase::new();
    let database = other_file.create();
    let app = router(database, ApiToken::new(API_TOKEN).unwrap());

    let invalid_base64 = call(
        &app,
        Method::PUT,
        "/v1/records",
        Some(API_TOKEN),
        r#"{"key":"users:1","value_base64":"not base64!"}"#,
    )
    .await;
    assert_eq!(invalid_base64.status(), StatusCode::BAD_REQUEST);

    let too_large_value = STANDARD.encode(vec![0u8; 512 * 1024 + 1]);
    let request_body = serde_json::json!({
        "key": "users:large",
        "value_base64": too_large_value
    })
    .to_string();
    let oversized = call(
        &app,
        Method::PUT,
        "/v1/records",
        Some(API_TOKEN),
        &request_body,
    )
    .await;
    assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let invalid_limit = call(
        &app,
        Method::GET,
        "/v1/records?prefix=&limit=101",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(invalid_limit.status(), StatusCode::BAD_REQUEST);

    assert!(ApiToken::new("too-short").is_err());
    assert!(ApiToken::new("valid-looking-token-but-has\nnewline").is_err());

    drop(app);
    let database = file.create();
    let error = serve(
        database,
        ApiToken::new(API_TOKEN).unwrap(),
        "0.0.0.0:0".parse().unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}

#[tokio::test]
async fn api_scan_rejects_large_existing_values_before_serializing_them() {
    let file = TestDatabase::new();
    let mut database = file.create();
    database.put(b"large", &vec![0u8; 512 * 1024 + 1]).unwrap();
    let app = router(database, ApiToken::new(API_TOKEN).unwrap());

    let get = call(&app, Method::GET, "/v1/records/large", Some(API_TOKEN), "").await;
    assert_eq!(get.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let scan = call(
        &app,
        Method::GET,
        "/v1/records?prefix=large",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(scan.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn api_scan_handles_control_character_keys_and_json_response_cap() {
    let file = TestDatabase::new();
    let mut database = file.create();

    let control_key = b"a\0\nb";
    database.put(control_key, b"demo").unwrap();
    let app = router(database, ApiToken::new(API_TOKEN).unwrap());
    let scan = call(
        &app,
        Method::GET,
        "/v1/records?prefix=&limit=100",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(scan.status(), StatusCode::OK);
    let body = to_bytes(scan.into_body(), 1024).await.unwrap();
    let rows: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(rows[0]["key"], "a\u{0000}\nb");
}

#[tokio::test]
async fn api_scan_rejects_when_actual_json_response_exceeds_cap() {
    let file = TestDatabase::new();
    let mut database = file.create();

    for i in 0u32..100 {
        let mut key = vec![0u8; 4090];
        key.extend_from_slice(&i.to_le_bytes());
        database.put(&key, b"x").unwrap();
    }

    let app = router(database, ApiToken::new(API_TOKEN).unwrap());
    let scan = call(
        &app,
        Method::GET,
        "/v1/records?prefix=&limit=100",
        Some(API_TOKEN),
        "",
    )
    .await;
    assert_eq!(scan.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = to_bytes(scan.into_body(), 1024).await.unwrap();
    let response: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(response["error"], "scan_too_large");
}

#[test]
fn api_token_comparison_handles_length_mismatch_without_short_circuiting_at_length_check() {
    assert!(constant_time_token_eq(b"same-token", b"same-token"));
    assert!(!constant_time_token_eq(b"short", b"shorter"));
    assert!(!constant_time_token_eq(
        &vec![b'a'; 4096],
        &vec![b'a'; 4097]
    ));
}

#[test]
fn api_storage_error_returns_generic_body_without_leaking_io_error_text() {
    let response = storage_error(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        "secret /tmp/internal/database.db",
    ));
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let body = runtime
        .block_on(to_bytes(response.into_body(), 1024))
        .unwrap();
    let response: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(response["error"], "database_operation_failed");
}
