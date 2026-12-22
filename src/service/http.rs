use std::io;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::sync::{Mutex, Semaphore};
use zeroize::Zeroizing;

use crate::audit::AuditLog;
use crate::security::{AccountStore, Action, SessionId, SessionManager};
use crate::Database;

const MAX_TOKEN_LENGTH: usize = 4096;
const MIN_TOKEN_LENGTH: usize = 32;
const MAX_JSON_BODY_BYTES: usize = 1024 * 1024;
const MAX_VALUE_BYTES: usize = 512 * 1024;
const MAX_SCAN_ROWS: usize = 100;
const MAX_SCAN_RAW_BYTES: usize = 512 * 1024;
const MAX_SCAN_JSON_BYTES: usize = 1024 * 1024;
const MAX_IN_FLIGHT_REQUESTS: usize = 16;

#[derive(Clone)]
pub struct ApiToken(Zeroizing<Vec<u8>>);

impl ApiToken {
    pub fn new(token: impl AsRef<[u8]>) -> io::Result<Self> {
        let token = token.as_ref();
        if !(MIN_TOKEN_LENGTH..=MAX_TOKEN_LENGTH).contains(&token.len()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "API token must contain between 32 and 4096 bytes",
            ));
        }
        if !token.iter().all(u8::is_ascii_graphic) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "API token must contain only visible ASCII characters",
            ));
        }
        Ok(Self(Zeroizing::new(token.to_vec())))
    }
}

#[derive(Clone)]
struct AppState {
    database: Arc<Mutex<Database>>,
    security: Option<SecurityRuntime>,
}

#[derive(Clone)]
struct AuthState {
    token: ApiToken,
    in_flight: Arc<Semaphore>,
    security: Option<SecurityRuntime>,
}

#[derive(Clone)]
struct SecurityRuntime {
    accounts: Arc<Mutex<AccountStore>>,
    sessions: Arc<Mutex<SessionManager>>,
    audit: Arc<Mutex<AuditLog>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutRecordRequest {
    key: String,
    value_base64: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScanQuery {
    prefix: String,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    name: String,
    password: String,
    mfa_code: Option<String>,
}

#[derive(Serialize)]
struct LoginResponse {
    session: String,
}

#[derive(Serialize)]
struct RecordResponse {
    key: String,
    value_base64: String,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

pub(crate) fn router(database: Database, token: ApiToken) -> Router {
    router_inner(database, token, None)
}

pub(crate) fn router_with_security(
    database: Database,
    token: ApiToken,
    accounts: AccountStore,
) -> Router {
    router_inner(
        database,
        token,
        Some(SecurityRuntime {
            accounts: Arc::new(Mutex::new(accounts)),
            sessions: Arc::new(Mutex::new(SessionManager::new())),
            audit: Arc::new(Mutex::new(AuditLog::new())),
        }),
    )
}

fn router_inner(database: Database, token: ApiToken, security: Option<SecurityRuntime>) -> Router {
    let state = AppState {
        database: Arc::new(Mutex::new(database)),
        security: security.clone(),
    };
    let auth_state = AuthState {
        token,
        in_flight: Arc::new(Semaphore::new(MAX_IN_FLIGHT_REQUESTS)),
        security,
    };
    let protected_routes = Router::new()
        .route(
            "/v1/records",
            get(scan_records)
                .put(put_record)
                .fallback(method_not_allowed),
        )
        .route(
            "/v1/records/{key}",
            get(get_record)
                .delete(delete_record)
                .fallback(method_not_allowed),
        )
        .route_layer(middleware::from_fn_with_state(
            auth_state,
            authorize_request,
        ))
        .with_state(state.clone())
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY_BYTES));

    Router::new()
        .route("/health", get(health).fallback(method_not_allowed))
        .route("/health/live", get(health).fallback(method_not_allowed))
        .route(
            "/health/ready",
            get(health_ready).fallback(method_not_allowed),
        )
        .route("/v1/security/login", axum::routing::post(login))
        .route("/v1/security/logout", axum::routing::post(logout))
        .fallback(not_found)
        .merge(protected_routes)
        .with_state(state)
}

async fn login(State(state): State<AppState>, Json(request): Json<LoginRequest>) -> Response {
    let Some(security) = &state.security else {
        return api_error(StatusCode::NOT_FOUND, "security_not_configured");
    };
    let account = {
        let accounts = security.accounts.lock().await;
        match accounts.authenticate(&request.name, &request.password) {
            Ok(account) => account,
            Err(_) => {
                let mut audit = security.audit.lock().await;
                let _ = audit.append(
                    Some(&request.name),
                    None,
                    "security.login",
                    "account",
                    "denied",
                );
                return api_error(StatusCode::UNAUTHORIZED, "unauthorized");
            }
        }
    };
    {
        let accounts = security.accounts.lock().await;
        if accounts.mfa_required(account) {
            let Some(code) = request.mfa_code.as_deref() else {
                return api_error(StatusCode::UNAUTHORIZED, "mfa_required");
            };
            match accounts.verify_mfa(account, code) {
                Ok(true) => {}
                Ok(false) | Err(_) => {
                    return api_error(StatusCode::UNAUTHORIZED, "unauthorized");
                }
            }
        }
    }
    let session = {
        let mut sessions = security.sessions.lock().await;
        match sessions.issue(account, std::time::Duration::from_secs(30 * 60)) {
            Ok(session) => session,
            Err(_) => {
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "database_operation_failed",
                )
            }
        }
    };
    let encoded = STANDARD.encode(&session.0);
    let mut audit = security.audit.lock().await;
    let _ = audit.append(
        Some(&request.name),
        Some(&encoded),
        "security.login",
        "account",
        "success",
    );
    Json(LoginResponse { session: encoded }).into_response()
}

async fn logout(State(state): State<AppState>, request: Request<Body>) -> Response {
    let Some(security) = &state.security else {
        return api_error(StatusCode::NOT_FOUND, "security_not_configured");
    };
    let Some(supplied) = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Session "))
    else {
        return unauthorized();
    };
    let Ok(bytes) = STANDARD.decode(supplied) else {
        return unauthorized();
    };
    let session = SessionId(bytes);
    let mut sessions = security.sessions.lock().await;
    if sessions.account(&session).is_none() {
        return unauthorized();
    }
    sessions.revoke(&session);
    let mut audit = security.audit.lock().await;
    let _ = audit.append(
        None,
        Some(supplied),
        "security.logout",
        "session",
        "success",
    );
    StatusCode::NO_CONTENT.into_response()
}

async fn health() -> &'static str {
    "ok"
}

async fn health_ready(State(state): State<AppState>) -> Response {
    match state.database.try_lock() {
        Ok(_) => "ok".into_response(),
        Err(_) => api_error(StatusCode::SERVICE_UNAVAILABLE, "database_busy"),
    }
}

async fn not_found() -> Response {
    api_error(StatusCode::NOT_FOUND, "not_found")
}

async fn method_not_allowed() -> Response {
    api_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
}

async fn authorize_request(
    State(state): State<AuthState>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let Some(supplied) = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    else {
        return unauthorized();
    };

    if let Some(bearer) = supplied.strip_prefix("Bearer ") {
        if !constant_time_token_eq(state.token.0.as_slice(), bearer.as_bytes()) {
            return unauthorized();
        }
    } else if let Some(session) = supplied.strip_prefix("Session ") {
        let Some(security) = &state.security else {
            return unauthorized();
        };
        let Ok(bytes) = STANDARD.decode(session) else {
            return unauthorized();
        };
        let account = {
            let mut sessions = security.sessions.lock().await;
            sessions.account(&SessionId(bytes))
        };
        let Some(account) = account else {
            return unauthorized();
        };
        let action = request_action(&request);
        let accounts = security.accounts.lock().await;
        if !accounts.authorize(account, action, b"") {
            return api_error(StatusCode::FORBIDDEN, "forbidden");
        }
    } else {
        return unauthorized();
    }

    let _permit = match state.in_flight.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => return api_error(StatusCode::SERVICE_UNAVAILABLE, "service_busy"),
    };

    next.run(request).await
}

fn request_action(request: &Request<Body>) -> Action {
    match *request.method() {
        axum::http::Method::GET if request.uri().path() == "/v1/records" => Action::Scan,
        axum::http::Method::GET => Action::Read,
        axum::http::Method::PUT => Action::Write,
        axum::http::Method::DELETE => Action::Delete,
        _ => Action::Administer,
    }
}

pub(crate) fn constant_time_token_eq(expected: &[u8], supplied: &[u8]) -> bool {
    let mut expected_fixed = Zeroizing::new([0u8; MAX_TOKEN_LENGTH]);
    let mut supplied_fixed = Zeroizing::new([0u8; MAX_TOKEN_LENGTH]);

    expected_fixed[..expected.len().min(MAX_TOKEN_LENGTH)]
        .copy_from_slice(&expected[..expected.len().min(MAX_TOKEN_LENGTH)]);
    supplied_fixed[..supplied.len().min(MAX_TOKEN_LENGTH)]
        .copy_from_slice(&supplied[..supplied.len().min(MAX_TOKEN_LENGTH)]);

    let expected_len = u16::try_from(expected.len()).unwrap_or(u16::MAX);
    let supplied_len = u16::try_from(supplied.len()).unwrap_or(u16::MAX);
    let length_matches = bool::from(expected_len.ct_eq(&supplied_len));
    let bytes_match = bool::from(expected_fixed.as_slice().ct_eq(supplied_fixed.as_slice()));
    length_matches && bytes_match
}

fn unauthorized() -> Response {
    let mut response = (
        StatusCode::UNAUTHORIZED,
        Json(ErrorResponse {
            error: "unauthorized",
        }),
    )
        .into_response();
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

async fn put_record(
    State(state): State<AppState>,
    Json(request): Json<PutRecordRequest>,
) -> Response {
    if let Err(response) = validate_key(request.key.as_bytes()) {
        return response;
    }
    let value = match STANDARD.decode(request.value_base64.as_bytes()) {
        Ok(value) if value.len() <= MAX_VALUE_BYTES => value,
        Ok(_) => return api_error(StatusCode::PAYLOAD_TOO_LARGE, "value_too_large"),
        Err(_) => return api_error(StatusCode::BAD_REQUEST, "invalid_base64"),
    };

    let mut database = state.database.lock().await;
    match database.put(request.key.as_bytes(), &value) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => storage_error(error),
    }
}

async fn get_record(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    if let Err(response) = validate_key(key.as_bytes()) {
        return response;
    }
    let database = state.database.lock().await;
    match database.get(key.as_bytes()) {
        Some(value) if value.len() <= MAX_VALUE_BYTES => Json(RecordResponse {
            key,
            value_base64: STANDARD.encode(value),
        })
        .into_response(),
        Some(_) => api_error(StatusCode::PAYLOAD_TOO_LARGE, "record_too_large"),
        None => api_error(StatusCode::NOT_FOUND, "record_not_found"),
    }
}

async fn delete_record(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    if let Err(response) = validate_key(key.as_bytes()) {
        return response;
    }
    let mut database = state.database.lock().await;
    match database.delete(key.as_bytes()) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => storage_error(error),
    }
}

async fn scan_records(State(state): State<AppState>, Query(query): Query<ScanQuery>) -> Response {
    if query.prefix.len() > crate::storage::MAX_KEY_LEN {
        return api_error(StatusCode::BAD_REQUEST, "prefix_too_long");
    }
    let limit = query.limit.unwrap_or(100);
    if !(1..=MAX_SCAN_ROWS).contains(&limit) {
        return api_error(StatusCode::BAD_REQUEST, "invalid_limit");
    }

    let database = state.database.lock().await;
    let mut total_bytes = 0usize;
    let mut response = Vec::with_capacity(limit);
    for (key, value) in database
        .scan_prefix(query.prefix.as_bytes())
        .take(limit + 1)
    {
        if response.len() == limit {
            return api_error(StatusCode::PAYLOAD_TOO_LARGE, "too_many_records");
        }
        let Some(next_total) = total_bytes
            .checked_add(key.len())
            .and_then(|total| total.checked_add(value.len()))
        else {
            return api_error(StatusCode::PAYLOAD_TOO_LARGE, "scan_too_large");
        };
        if next_total > MAX_SCAN_RAW_BYTES {
            return api_error(StatusCode::PAYLOAD_TOO_LARGE, "scan_too_large");
        }
        total_bytes = next_total;

        let Ok(key) = std::str::from_utf8(key) else {
            return api_error(StatusCode::UNPROCESSABLE_ENTITY, "non_text_key");
        };
        response.push(RecordResponse {
            key: key.to_owned(),
            value_base64: STANDARD.encode(value),
        });
        let serialized = match serde_json::to_vec(&response) {
            Ok(serialized) => serialized,
            Err(_) => {
                eprintln!("database API scan response serialization failed: kind=serialization");
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "database_operation_failed",
                );
            }
        };
        if serialized.len() > MAX_SCAN_JSON_BYTES {
            return api_error(StatusCode::PAYLOAD_TOO_LARGE, "scan_too_large");
        }
    }
    Json(response).into_response()
}

fn validate_key(key: &[u8]) -> Result<(), Response> {
    if key.is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "empty_key"));
    }
    if key.len() > crate::storage::MAX_KEY_LEN {
        return Err(api_error(StatusCode::BAD_REQUEST, "key_too_long"));
    }
    Ok(())
}

pub(crate) fn storage_error(error: io::Error) -> Response {
    if error.kind() == io::ErrorKind::InvalidInput {
        return api_error(StatusCode::BAD_REQUEST, "invalid_record");
    }
    eprintln!(
        "database API storage operation failed: kind={:?}",
        error.kind()
    );
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "database_operation_failed",
    )
}

fn api_error(status: StatusCode, code: &'static str) -> Response {
    (status, Json(ErrorResponse { error: code })).into_response()
}

#[cfg(test)]
mod tests {
    use std::future;
    use std::sync::Arc;

    use axum::body::{to_bytes, Body};
    use axum::extract::Extension;
    use axum::http::{Request, StatusCode};
    use axum::middleware;
    use axum::routing::get;
    use axum::Router;
    use serde_json::Value;
    use tokio::sync::{Notify, Semaphore};
    use tower::ServiceExt;

    use super::{authorize_request, router_with_security, ApiToken, AuthState};
    use crate::security::{AccountStore, Role};

    const API_TOKEN: &str = "test-only-token-with-at-least-32-bytes";

    async fn hold_request(Extension(entered): Extension<Arc<Notify>>) -> &'static str {
        entered.notify_one();
        future::pending().await
    }

    fn authorized_request(path: &str) -> Request<Body> {
        Request::builder()
            .uri(path)
            .header("authorization", format!("Bearer {API_TOKEN}"))
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn authenticated_requests_over_the_in_flight_limit_fail_fast() {
        let state = AuthState {
            token: ApiToken::new(API_TOKEN).unwrap(),
            in_flight: Arc::new(Semaphore::new(1)),
            security: None,
        };
        let entered = Arc::new(Notify::new());
        let app = Router::new()
            .route("/hold", get(hold_request))
            .route("/quick", get(|| async { StatusCode::OK }))
            .route_layer(middleware::from_fn_with_state(state, authorize_request))
            .layer(Extension(entered.clone()));

        let first_app = app.clone();
        let first =
            tokio::spawn(async move { first_app.oneshot(authorized_request("/hold")).await });
        entered.notified().await;

        let overloaded = app
            .clone()
            .oneshot(authorized_request("/hold"))
            .await
            .unwrap();
        assert_eq!(overloaded.status(), StatusCode::SERVICE_UNAVAILABLE);

        first.abort();
        let _ = first.await;
        let after_cancel = app.oneshot(authorized_request("/quick")).await.unwrap();
        assert_eq!(after_cancel.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn security_login_can_authorize_a_reader_session() {
        let mut accounts = AccountStore::new();
        accounts
            .create("reader", "correct horse battery staple", &[Role::Reader])
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "re-load-security-api-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut database =
            crate::Database::create_encrypted(&path, "correct horse battery staple").unwrap();
        database.put(b"key", b"value").unwrap();
        let app = router_with_security(database, ApiToken::new(API_TOKEN).unwrap(), accounts);

        let login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"name":"reader","password":"correct horse battery staple"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login.status(), StatusCode::OK);
        let login_body = to_bytes(login.into_body(), 4096).await.unwrap();
        let login: Value = serde_json::from_slice(&login_body).unwrap();
        let session = login["session"].as_str().unwrap();

        let authorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/records/key")
                    .header("authorization", format!("Session {session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(authorized.status(), StatusCode::OK);
        drop(app);
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn security_logout_revokes_the_session() {
        let mut accounts = AccountStore::new();
        accounts
            .create("reader", "correct horse battery staple", &[Role::Reader])
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "re-load-security-logout-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut database =
            crate::Database::create_encrypted(&path, "correct horse battery staple").unwrap();
        database.put(b"key", b"value").unwrap();
        let app = router_with_security(database, ApiToken::new(API_TOKEN).unwrap(), accounts);

        let login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"name":"reader","password":"correct horse battery staple"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let login_body = to_bytes(login.into_body(), 4096).await.unwrap();
        let login: Value = serde_json::from_slice(&login_body).unwrap();
        let session = login["session"].as_str().unwrap().to_owned();

        let logout = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/logout")
                    .header("authorization", format!("Session {session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(logout.status(), StatusCode::NO_CONTENT);

        let revoked = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/records/key")
                    .header("authorization", format!("Session {session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(revoked.status(), StatusCode::UNAUTHORIZED);
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn security_login_requires_mfa_when_enrolled() {
        let mut accounts = AccountStore::new();
        let id = accounts
            .create("mfa", "correct horse battery staple", &[Role::Reader])
            .unwrap();
        accounts.enroll_mfa(id).unwrap();
        let path = std::env::temp_dir().join(format!(
            "re-load-security-mfa-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database =
            crate::Database::create_encrypted(&path, "correct horse battery staple").unwrap();
        let app = router_with_security(database, ApiToken::new(API_TOKEN).unwrap(), accounts);

        let missing_mfa = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"name":"mfa","password":"correct horse battery staple"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_mfa.status(), StatusCode::UNAUTHORIZED);
        let _ = std::fs::remove_file(path);
    }
}
