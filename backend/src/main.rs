mod domain;

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use domain::{
    validate_amount, validate_balanced, validate_claims_for_project, validate_transfer_limits,
    Posting, SessionClaims, Side,
};
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rand::{distributions::Alphanumeric, Rng};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{mysql::MySqlPoolOptions, MySql, MySqlPool, Row, Transaction};
use std::{
    net::SocketAddr,
    time::{SystemTime, UNIX_EPOCH},
};
use tower_http::services::{ServeDir, ServeFile};
use tracing::{info, warn};
use url::Url;
use uuid::Uuid;

const SESSION_COOKIE: &str = "webdev_app_session";
const OAUTH_COOKIE: &str = "aegis_oauth_nonce";
const SESSION_SECONDS: i64 = 60 * 60 * 24 * 7;

#[derive(Clone)]
struct AppState {
    pool: MySqlPool,
    http: Client,
    project_id: String,
    jwt_secret: String,
    oauth_portal_url: String,
    oauth_api_url: String,
    admin_email: Option<String>,
}

fn app_role_for_identity(identity_email: &str, admin_email: Option<&str>) -> &'static str {
    let Some(allowlisted) = admin_email.map(str::trim).filter(|value| !value.is_empty()) else {
        return "customer";
    };
    if identity_email.trim().eq_ignore_ascii_case(allowlisted) {
        "admin"
    } else {
        "customer"
    }
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }
    fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Sign in to continue.",
        )
    }
    fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message)
    }
    fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }
    fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "conflict", message)
    }
    fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "The request could not be completed. Please try again.",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({"error":{"code":self.code,"message":self.message}})),
        )
            .into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

#[derive(Debug, Clone)]
struct User {
    id: String,
    name: String,
    email: String,
    role: String,
}

fn db_error() -> ApiError {
    warn!(category = "database", "database operation failed");
    ApiError::internal()
}

async fn security_headers(req: Request<Body>, next: Next) -> Response {
    let mut response = next.run(req).await;
    let h = response.headers_mut();
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'self'; base-uri 'self'; form-action 'self'; object-src 'none'; img-src 'self' data: https:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'"),
    );
    h.insert(
        "referrer-policy",
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    h.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    response
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "aegisbank_backend=info,tower_http=warn".into()),
        )
        .init();
    let db_url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
    let project_id =
        std::env::var("MANUS_PROJECT_ID").map_err(|_| "MANUS_PROJECT_ID is required")?;
    let jwt_secret =
        std::env::var("MANUS_JWT_SECRET").map_err(|_| "MANUS_JWT_SECRET is required")?;
    let oauth_portal_url = std::env::var("MANUS_OAUTH_PORTAL_URL")
        .map_err(|_| "MANUS_OAUTH_PORTAL_URL is required")?;
    let oauth_api_url =
        std::env::var("MANUS_OAUTH_API_URL").map_err(|_| "MANUS_OAUTH_API_URL is required")?;
    let admin_email = std::env::var("AEGISBANK_ADMIN_EMAIL")
        .ok()
        .map(|email| email.trim().to_ascii_lowercase())
        .filter(|email| !email.is_empty());
    let pool = MySqlPoolOptions::new()
        .max_connections(10)
        .connect(&db_url)
        .await
        .map_err(|_| "database connection failed")?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|_| "database migration failed")?;
    let state = AppState {
        pool,
        http: Client::builder()
            .timeout(std::time::Duration::from_secs(12))
            .build()?,
        project_id,
        jwt_secret,
        oauth_portal_url,
        oauth_api_url,
        admin_email,
    };
    let api = Router::new()
        .route("/_app/health", get(health))
        .route("/api/auth/me", get(auth_me))
        .route("/api/auth/start", post(auth_start))
        .route("/api/auth/callback", get(auth_callback))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/dashboard", get(dashboard))
        .route("/api/accounts", get(accounts))
        .route("/api/accounts/:id/statement", get(account_statement))
        .route("/api/activity", get(activity))
        .route("/api/transfers", post(transfer))
        .route("/api/security", get(security_center))
        .route("/api/admin/overview", get(admin_overview))
        .route("/api/admin/accounts", get(admin_accounts))
        .route("/api/admin/accounts/:id/freeze", post(admin_freeze))
        .route("/api/admin/accounts/:id/unfreeze", post(admin_unfreeze))
        .route("/api/admin/audit", get(admin_audit))
        .route(
            "/api/*path",
            any(|| async { ApiError::not_found("API route not found.") }),
        )
        .route_service("/", ServeFile::new("dist/index.html"))
        .route_service("/accounts", ServeFile::new("dist/index.html"))
        .route_service("/transfers", ServeFile::new("dist/index.html"))
        .route_service("/activity", ServeFile::new("dist/index.html"))
        .route_service("/security", ServeFile::new("dist/index.html"))
        .route_service("/admin", ServeFile::new("dist/index.html"))
        .route_service("/404", ServeFile::new("dist/index.html"))
        .fallback_service(ServeDir::new("dist").append_index_html_on_directories(true))
        .with_state(state)
        .layer(middleware::from_fn(security_headers));
    let port = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or_else(|| {
            if matches!(
                std::env::var("APP_ENV").as_deref(),
                Ok("preview") | Ok("development")
            ) {
                3001
            } else {
                3000
            }
        });
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    info!(port, "AegisBank API listening");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, api).await?;
    Ok(())
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    let db = if sqlx::query("SELECT 1").execute(&state.pool).await.is_ok() {
        "ok"
    } else {
        "unavailable"
    };
    let status = if db == "ok" {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({"status": if db == "ok" {"ok"} else {"degraded"}, "database":db})),
    )
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn origin_url(headers: &HeaderMap) -> ApiResult<Url> {
    let raw = header_text(headers, "origin")
        .ok_or_else(|| ApiError::forbidden("A browser Origin header is required."))?;
    let parsed =
        Url::parse(raw).map_err(|_| ApiError::forbidden("The request Origin is invalid."))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ApiError::forbidden("The request Origin is invalid."));
    }
    Ok(parsed)
}

fn validate_same_origin(headers: &HeaderMap) -> ApiResult<()> {
    let origin = origin_url(headers)?;
    let host = header_text(headers, "host")
        .ok_or_else(|| ApiError::forbidden("The request host is unavailable."))?;
    let scheme = header_text(headers, "x-forwarded-proto")
        .unwrap_or(origin.scheme())
        .split(',')
        .next()
        .unwrap_or("https")
        .trim();
    let host_url = Url::parse(&format!("{scheme}://{host}"))
        .map_err(|_| ApiError::forbidden("The request host is invalid."))?;
    if origin.host_str() != host_url.host_str()
        || origin.port_or_known_default() != host_url.port_or_known_default()
        || origin.scheme() != scheme
    {
        return Err(ApiError::forbidden(
            "Cross-origin requests are not allowed.",
        ));
    }
    Ok(())
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookie = header_text(headers, "cookie")?;
    cookie
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then(|| value.to_owned()))
}

fn set_cookie(headers: &mut HeaderMap, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        headers.append(header::SET_COOKIE, v);
    }
}

fn random_token(bytes: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(bytes)
        .map(char::from)
        .collect()
}

fn hash_hex(value: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

async fn require_user(state: &AppState, headers: &HeaderMap) -> ApiResult<(User, SessionClaims)> {
    let token = cookie_value(headers, SESSION_COOKIE).ok_or_else(ApiError::unauthorized)?;
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;
    validation.required_spec_claims = ["exp", "iat"].iter().map(|s| s.to_string()).collect();
    let data = decode::<SessionClaims>(
        &token,
        &DecodingKey::from_secret(state.jwt_secret.as_bytes()),
        &validation,
    )
    .map_err(|_| ApiError::unauthorized())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as usize;
    let mut claims = data.claims;
    validate_claims_for_project(&claims, &state.project_id, now)
        .map_err(|_| ApiError::unauthorized())?;
    if !claims.aegis_session {
        claims.jti = gateway_session_id(&token);
        claims.csrf = gateway_csrf(&state.jwt_secret, &token);
        if let Some(user) = load_session_user(state, &claims).await? {
            return Ok((user, claims));
        }
        let user = sync_gateway_identity(state, &claims, &token).await?;
        return Ok((user, claims));
    }
    if claims.jti.is_empty() || claims.csrf.is_empty() {
        return Err(ApiError::unauthorized());
    }
    let user = load_session_user(state, &claims)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    Ok((user, claims))
}

async fn load_session_user(state: &AppState, claims: &SessionClaims) -> ApiResult<Option<User>> {
    let row = sqlx::query("SELECT u.id,u.display_name,u.email,u.role FROM users u JOIN user_sessions s ON s.user_id=u.id WHERE u.open_id=? AND s.jti=? AND s.revoked_at IS NULL AND s.expires_at > UTC_TIMESTAMP(6) AND NOT EXISTS (SELECT 1 FROM revoked_sessions r WHERE r.jti=s.jti)")
        .bind(&claims.open_id).bind(&claims.jti).fetch_optional(&state.pool).await.map_err(|_| db_error())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut user = User {
        id: row.try_get("id").map_err(|_| db_error())?,
        name: row.try_get("display_name").map_err(|_| db_error())?,
        email: row.try_get("email").map_err(|_| db_error())?,
        role: row.try_get("role").map_err(|_| db_error())?,
    };
    if user.role == app_role_for_identity(&user.email, state.admin_email.as_deref()) {
        return Ok(Some(user));
    }

    let mut tx = state.pool.begin().await.map_err(|_| db_error())?;
    let current = sqlx::query("SELECT display_name,email,role FROM users WHERE id=? FOR UPDATE")
        .bind(&user.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    if let Some(row) = current {
        let name: String = row.try_get("display_name").map_err(|_| db_error())?;
        let email: String = row.try_get("email").map_err(|_| db_error())?;
        let previous_role: String = row.try_get("role").map_err(|_| db_error())?;
        let assigned_role = app_role_for_identity(&email, state.admin_email.as_deref());
        if previous_role != assigned_role {
            sqlx::query("UPDATE users SET role=? WHERE id=?")
                .bind(assigned_role)
                .bind(&user.id)
                .execute(&mut *tx)
                .await
                .map_err(|_| db_error())?;
            append_audit(
                &mut tx,
                Some(&user.id),
                "auth.role_reconciled",
                "user",
                Some(&user.id),
                json!({"from":previous_role,"to":assigned_role,"reason":"session_allowlist_reconciliation"}),
            )
            .await?;
        }
        user.name = name;
        user.email = email;
        user.role = assigned_role.to_string();
        tx.commit().await.map_err(|_| db_error())?;
        Ok(Some(user))
    } else {
        tx.rollback().await.map_err(|_| db_error())?;
        Ok(None)
    }
}

fn gateway_session_id(token: &str) -> String {
    format!("gw{}", &hash_hex(token)[..34])
}

fn gateway_csrf(secret: &str, token: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut key = [0_u8; 64];
    if secret.len() > key.len() {
        key[..32].copy_from_slice(&Sha256::digest(secret.as_bytes()));
    } else {
        key[..secret.len()].copy_from_slice(secret.as_bytes());
    }
    let mut inner_pad = [0x36_u8; 64];
    let mut outer_pad = [0x5c_u8; 64];
    for index in 0..64 {
        inner_pad[index] ^= key[index];
        outer_pad[index] ^= key[index];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(token.as_bytes());
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner.finalize());
    format!("{:x}", outer.finalize())
}

async fn sync_gateway_identity(
    state: &AppState,
    claims: &SessionClaims,
    token: &str,
) -> ApiResult<User> {
    let identity_url = format!(
        "{}/webdev.v1.WebDevAuthPublicService/GetUserInfoWithJwt",
        state.oauth_api_url.trim_end_matches('/')
    );
    let response = state
        .http
        .post(identity_url)
        .json(&json!({"jwtToken":token,"projectId":state.project_id}))
        .send()
        .await
        .map_err(|_| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "identity_unavailable",
                "Sign-in service is temporarily unavailable.",
            )
        })?;
    if !response.status().is_success() {
        return Err(ApiError::unauthorized());
    }
    let identity: PlatformUser = response
        .json()
        .await
        .map_err(|_| ApiError::unauthorized())?;
    if identity.open_id != claims.open_id
        || identity.name.trim().is_empty()
        || identity.email.trim().is_empty()
    {
        return Err(ApiError::unauthorized());
    }
    let expires_seconds = i64::try_from(claims.exp).map_err(|_| ApiError::unauthorized())?;
    let expires_at =
        DateTime::<Utc>::from_timestamp(expires_seconds, 0).ok_or_else(ApiError::unauthorized)?;
    let mut tx = state.pool.begin().await.map_err(|_| db_error())?;
    let assigned_role = app_role_for_identity(&identity.email, state.admin_email.as_deref());
    let existing = sqlx::query("SELECT id,role FROM users WHERE open_id=? FOR UPDATE")
        .bind(&identity.open_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    let (user_id, previous_role, first_login) = if let Some(row) = existing {
        (
            row.try_get::<String, _>("id").map_err(|_| db_error())?,
            Some(row.try_get::<String, _>("role").map_err(|_| db_error())?),
            false,
        )
    } else {
        let user_id = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO users (id,open_id,display_name,email,role) VALUES (?,?,?,?,?)")
            .bind(&user_id)
            .bind(&identity.open_id)
            .bind(identity.name.trim())
            .bind(identity.email.trim())
            .bind(assigned_role)
            .execute(&mut *tx)
            .await
            .map_err(|_| db_error())?;
        create_opening_accounts(&mut tx, &user_id).await?;
        (user_id, None, true)
    };
    sqlx::query("UPDATE users SET display_name=?,email=?,role=? WHERE id=?")
        .bind(identity.name.trim())
        .bind(identity.email.trim())
        .bind(assigned_role)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    if previous_role.as_deref() != Some(assigned_role) {
        append_audit(
            &mut tx,
            Some(&user_id),
            "auth.role_reconciled",
            "user",
            Some(&user_id),
            json!({"from":previous_role,"to":assigned_role}),
        )
        .await?;
    }
    append_audit(
        &mut tx,
        Some(&user_id),
        "auth.gateway_sign_in",
        "user",
        Some(&user_id),
        json!({"firstLogin":first_login}),
    )
    .await?;
    sqlx::query("INSERT INTO user_sessions (jti,user_id,expires_at) VALUES (?,?,?) ON DUPLICATE KEY UPDATE expires_at=GREATEST(expires_at,VALUES(expires_at))")
        .bind(&claims.jti)
        .bind(&user_id)
        .bind(expires_at.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    tx.commit().await.map_err(|_| db_error())?;
    info!(
        result = "success",
        first_login,
        role = assigned_role,
        "gateway identity synced"
    );
    Ok(User {
        id: user_id,
        name: identity.name.trim().to_string(),
        email: identity.email.trim().to_string(),
        role: assigned_role.to_string(),
    })
}

fn require_csrf(headers: &HeaderMap, claims: &SessionClaims) -> ApiResult<()> {
    validate_same_origin(headers)?;
    if header_text(headers, "x-csrf-token") != Some(claims.csrf.as_str()) {
        return Err(ApiError::forbidden(
            "The security token is missing or invalid. Refresh and try again.",
        ));
    }
    Ok(())
}

fn cookie_clear(name: &str) -> String {
    format!("{name}=; HttpOnly; Secure; SameSite=None; Path=/; Max-Age=0")
}

async fn auth_me(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let (user, claims) = require_user(&state, &headers).await?;
    Ok(Json(
        json!({"user":{"id":user.id,"name":user.name,"email":user.email,"role":user.role},"csrfToken":claims.csrf}),
    ))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OAuthState {
    redirect_uri: String,
    nonce: String,
}

async fn auth_start(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<(HeaderMap, Json<Value>)> {
    validate_same_origin(&headers)?;
    let origin = origin_url(&headers)?;
    let redirect_uri = format!("{}api/auth/callback", origin.as_str());
    let nonce = random_token(32);
    let state_json = serde_json::to_vec(&OAuthState {
        redirect_uri: redirect_uri.clone(),
        nonce: nonce.clone(),
    })
    .map_err(|_| ApiError::internal())?;
    let state_token = URL_SAFE_NO_PAD.encode(state_json);
    let expires = Utc::now() + Duration::minutes(10);
    sqlx::query(
        "INSERT INTO oauth_states (state_hash,nonce_hash,redirect_uri,expires_at) VALUES (?,?,?,?)",
    )
    .bind(hash_hex(&state_token))
    .bind(hash_hex(&nonce))
    .bind(&redirect_uri)
    .bind(expires.naive_utc())
    .execute(&state.pool)
    .await
    .map_err(|_| db_error())?;
    let mut portal = Url::parse(&format!(
        "{}/app-auth",
        state.oauth_portal_url.trim_end_matches('/')
    ))
    .map_err(|_| ApiError::internal())?;
    portal
        .query_pairs_mut()
        .append_pair("appId", &state.project_id)
        .append_pair("redirectUri", &redirect_uri)
        .append_pair("state", &state_token)
        .append_pair("responseType", "code");
    let mut response_headers = HeaderMap::new();
    set_cookie(&mut response_headers, &format!("{OAUTH_COOKIE}={nonce}; HttpOnly; Secure; SameSite=None; Path=/api/auth/callback; Max-Age=600"));
    Ok((
        response_headers,
        Json(json!({"authorizationUrl":portal.as_str()})),
    ))
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: String,
    state: String,
    error: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExchangeResponse {
    #[serde(alias = "token")]
    access_token: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlatformUser {
    open_id: String,
    name: String,
    email: String,
}

async fn auth_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> ApiResult<Response> {
    if query.error.is_some()
        || query.code.is_empty()
        || query.code.len() > 4096
        || query.state.len() > 8192
    {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_failed",
            "Sign-in could not be completed. Please try again.",
        ));
    }
    let nonce = cookie_value(&headers, OAUTH_COOKIE).ok_or_else(|| {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_failed",
            "Sign-in verification failed. Please start again.",
        )
    })?;
    let state_bytes = URL_SAFE_NO_PAD
        .decode(&query.state)
        .map_err(|_| ApiError::bad_request("The sign-in state is invalid."))?;
    let parsed: OAuthState = serde_json::from_slice(&state_bytes)
        .map_err(|_| ApiError::bad_request("The sign-in state is invalid."))?;
    let saved = sqlx::query("UPDATE oauth_states SET consumed_at=UTC_TIMESTAMP(6) WHERE state_hash=? AND nonce_hash=? AND redirect_uri=? AND consumed_at IS NULL AND expires_at>UTC_TIMESTAMP(6)")
        .bind(hash_hex(&query.state)).bind(hash_hex(&nonce)).bind(&parsed.redirect_uri).execute(&state.pool).await.map_err(|_| db_error())?;
    if saved.rows_affected() != 1 || parsed.nonce != nonce {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_failed",
            "Sign-in verification failed or expired. Please start again.",
        ));
    }
    let exchange_url = format!(
        "{}/webdev.v1.WebDevAuthPublicService/ExchangeToken",
        state.oauth_api_url.trim_end_matches('/')
    );
    let exchange = state.http.post(exchange_url).json(&json!({"clientId":state.project_id,"grantType":"authorization_code","code":query.code,"redirectUri":parsed.redirect_uri})).send().await.map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY,"oauth_unavailable","Sign-in service is temporarily unavailable."))?;
    if !exchange.status().is_success() {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_failed",
            "Sign-in could not be verified.",
        ));
    }
    let exchange_body: ExchangeResponse = exchange.json().await.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "oauth_invalid_response",
            "Sign-in service returned an invalid response.",
        )
    })?;
    if exchange_body.access_token.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_failed",
            "Sign-in could not be verified.",
        ));
    }
    let user_url = format!(
        "{}/webdev.v1.WebDevAuthPublicService/GetUserInfo",
        state.oauth_api_url.trim_end_matches('/')
    );
    let identity_response = state
        .http
        .post(user_url)
        .json(&json!({"accessToken":exchange_body.access_token}))
        .send()
        .await
        .map_err(|_| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "oauth_unavailable",
                "Sign-in service is temporarily unavailable.",
            )
        })?;
    if !identity_response.status().is_success() {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_failed",
            "Sign-in identity could not be verified.",
        ));
    }
    let identity: PlatformUser = identity_response.json().await.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "oauth_invalid_response",
            "Sign-in service returned an invalid identity.",
        )
    })?;
    if identity.open_id.trim().is_empty()
        || identity.name.trim().is_empty()
        || identity.email.trim().is_empty()
    {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_invalid_identity",
            "Sign-in service returned an incomplete identity.",
        ));
    }
    let mut tx = state.pool.begin().await.map_err(|_| db_error())?;
    let assigned_role = app_role_for_identity(&identity.email, state.admin_email.as_deref());
    let existing = sqlx::query("SELECT id,role FROM users WHERE open_id=? FOR UPDATE")
        .bind(&identity.open_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    let (user_id, previous_role, first_login) = if let Some(row) = existing {
        (
            row.try_get::<String, _>("id").map_err(|_| db_error())?,
            Some(row.try_get::<String, _>("role").map_err(|_| db_error())?),
            false,
        )
    } else {
        let uid = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO users (id,open_id,display_name,email,role) VALUES (?,?,?,?,?)")
            .bind(&uid)
            .bind(&identity.open_id)
            .bind(identity.name.trim())
            .bind(identity.email.trim())
            .bind(assigned_role)
            .execute(&mut *tx)
            .await
            .map_err(|_| db_error())?;
        create_opening_accounts(&mut tx, &uid).await?;
        (uid, None, true)
    };
    sqlx::query("UPDATE users SET display_name=?,email=?,role=? WHERE id=?")
        .bind(identity.name.trim())
        .bind(identity.email.trim())
        .bind(assigned_role)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    if previous_role.as_deref() != Some(assigned_role) {
        append_audit(
            &mut tx,
            Some(&user_id),
            "auth.role_reconciled",
            "user",
            Some(&user_id),
            json!({"from":previous_role,"to":assigned_role}),
        )
        .await?;
    }
    append_audit(
        &mut tx,
        Some(&user_id),
        "auth.sign_in",
        "user",
        Some(&user_id),
        json!({"result":"success"}),
    )
    .await?;
    let jti = Uuid::new_v4().to_string();
    let csrf = random_token(32);
    let issued = Utc::now();
    let claims = SessionClaims {
        app_id: state.project_id.clone(),
        open_id: identity.open_id.clone(),
        iat: issued.timestamp() as usize,
        exp: (issued + Duration::seconds(SESSION_SECONDS)).timestamp() as usize,
        jti: jti.clone(),
        csrf,
        aegis_session: true,
    };
    let token = encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
    )
    .map_err(|_| ApiError::internal())?;
    sqlx::query("INSERT INTO user_sessions (jti,user_id,expires_at) VALUES (?,?,?)")
        .bind(&jti)
        .bind(&user_id)
        .bind((issued + Duration::seconds(SESSION_SECONDS)).naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    tx.commit().await.map_err(|_| db_error())?;
    info!(
        result = "success",
        first_login,
        role = assigned_role,
        "OAuth sign-in completed"
    );
    let redirect_target = Url::parse(&parsed.redirect_uri).map_err(|_| ApiError::internal())?;
    let mut response = Redirect::to(&format!(
        "{}://{}{}",
        redirect_target.scheme(),
        redirect_target.host_str().unwrap_or_default(),
        redirect_target
            .port()
            .map(|p| format!(":{p}"))
            .unwrap_or_default()
    ))
    .into_response();
    set_cookie(response.headers_mut(), &format!("{SESSION_COOKIE}={token}; HttpOnly; Secure; SameSite=None; Path=/; Max-Age={SESSION_SECONDS}"));
    set_cookie(
        response.headers_mut(),
        &format!(
            "{OAUTH_COOKIE}=; HttpOnly; Secure; SameSite=None; Path=/api/auth/callback; Max-Age=0"
        ),
    );
    Ok(response)
}

async fn create_opening_accounts(tx: &mut Transaction<'_, MySql>, user_id: &str) -> ApiResult<()> {
    let system_id = Uuid::new_v4().to_string();
    sqlx::query("INSERT IGNORE INTO ledger_accounts (id,owner_user_id,account_number,account_type,status,currency,is_system) VALUES (?,NULL,'SYS-EQUITY-USD','system','active','USD',TRUE)")
        .bind(system_id).execute(&mut **tx).await.map_err(|_| db_error())?;
    let system: String = sqlx::query(
        "SELECT id FROM ledger_accounts WHERE account_number='SYS-EQUITY-USD' FOR UPDATE",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| db_error())?
    .try_get("id")
    .map_err(|_| db_error())?;
    let checking = setting_amount(&mut **tx, "synthetic_opening_checking_minor", 250_000).await?;
    let savings = setting_amount(&mut **tx, "synthetic_opening_savings_minor", 100_000).await?;
    for (kind, amount) in [("checking", checking), ("savings", savings)] {
        if amount <= 0 {
            continue;
        }
        let account_id = Uuid::new_v4().to_string();
        let account_number = format!("AG{}", random_token(12).to_uppercase());
        sqlx::query("INSERT INTO ledger_accounts (id,owner_user_id,account_number,account_type,status,currency) VALUES (?,?,?,?,'active','USD')")
            .bind(&account_id).bind(user_id).bind(account_number).bind(kind).execute(&mut **tx).await.map_err(|_| db_error())?;
        let ref_id = format!(
            "SYN-{}",
            Uuid::new_v4().simple().to_string()[..20].to_uppercase()
        );
        let postings = [
            (system.as_str(), Side::Debit, amount),
            (account_id.as_str(), Side::Credit, amount),
        ];
        insert_journal(
            tx,
            &ref_id,
            "opening_funding",
            amount,
            "USD",
            "Synthetic portfolio opening balance — not external funds",
            Some(user_id),
            None,
            &postings,
        )
        .await?;
        append_audit(
            tx,
            Some(user_id),
            "account.synthetic_opening",
            "account",
            Some(&account_id),
            json!({"currency":"USD","amountMinor":amount,"source":"portfolio_synthetic_funds"}),
        )
        .await?;
    }
    Ok(())
}

async fn setting_amount(
    conn: &mut sqlx::MySqlConnection,
    key: &str,
    fallback: i64,
) -> ApiResult<i64> {
    let row = sqlx::query("SELECT setting_value FROM app_settings WHERE setting_key=?")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| db_error())?;
    Ok(row
        .and_then(|r| r.try_get::<String, _>("setting_value").ok())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(fallback))
}

async fn append_audit(
    tx: &mut Transaction<'_, MySql>,
    actor: Option<&str>,
    event: &str,
    entity: &str,
    entity_id: Option<&str>,
    details: Value,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO audit_events (id,actor_user_id,event_type,entity_type,entity_id,details_json) VALUES (?,?,?,?,?,?)")
        .bind(Uuid::new_v4().to_string()).bind(actor).bind(event).bind(entity).bind(entity_id).bind(details).execute(&mut **tx).await.map_err(|_| db_error())?;
    Ok(())
}

async fn insert_journal(
    tx: &mut Transaction<'_, MySql>,
    reference: &str,
    kind: &str,
    amount: i64,
    currency: &str,
    memo: &str,
    user_id: Option<&str>,
    idempotency: Option<&str>,
    postings: &[(&str, Side, i64)],
) -> ApiResult<String> {
    let domain_postings: Vec<Posting> = postings
        .iter()
        .map(|(_, side, amount_minor)| Posting {
            side: *side,
            amount_minor: *amount_minor,
        })
        .collect();
    validate_balanced(&domain_postings).map_err(|message| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "ledger_invariant",
            message,
        )
    })?;
    let journal_id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO journal_transactions (id,reference,kind,status,amount_minor,currency,memo,created_by_user_id,idempotency_key) VALUES (?,?,?,'posted',?,?,?,?,?)")
        .bind(&journal_id).bind(reference).bind(kind).bind(amount).bind(currency).bind(memo).bind(user_id).bind(idempotency).execute(&mut **tx).await.map_err(|_| db_error())?;
    for (account_id, side, amount_minor) in postings {
        sqlx::query("INSERT INTO ledger_entries (id,journal_transaction_id,account_id,side,amount_minor) VALUES (?,?,?,?,?)")
            .bind(Uuid::new_v4().to_string()).bind(&journal_id).bind(account_id).bind(match side {Side::Debit=>"debit",Side::Credit=>"credit"}).bind(amount_minor).execute(&mut **tx).await.map_err(|_| db_error())?;
    }
    Ok(journal_id)
}

async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let (user, claims) = require_user(&state, &headers).await?;
    require_csrf(&headers, &claims)?;
    let mut tx = state.pool.begin().await.map_err(|_| db_error())?;
    sqlx::query("UPDATE user_sessions SET revoked_at=UTC_TIMESTAMP(6) WHERE jti=? AND user_id=? AND revoked_at IS NULL").bind(&claims.jti).bind(&user.id).execute(&mut *tx).await.map_err(|_| db_error())?;
    sqlx::query("INSERT IGNORE INTO revoked_sessions (jti,expires_at) VALUES (?,?)")
        .bind(&claims.jti)
        .bind(
            DateTime::<Utc>::from_timestamp(claims.exp as i64, 0)
                .unwrap_or_else(Utc::now)
                .naive_utc(),
        )
        .execute(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    append_audit(
        &mut tx,
        Some(&user.id),
        "auth.sign_out",
        "session",
        Some(&claims.jti),
        json!({"result":"success"}),
    )
    .await?;
    tx.commit().await.map_err(|_| db_error())?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    set_cookie(response.headers_mut(), &cookie_clear(SESSION_COOKIE));
    Ok(response)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountView {
    id: String,
    account_number: String,
    #[serde(rename = "type")]
    account_type: String,
    status: String,
    currency: String,
    balance_minor: i64,
}

async fn user_accounts(pool: &MySqlPool, user_id: &str) -> ApiResult<Vec<AccountView>> {
    let rows=sqlx::query("SELECT a.id,a.account_number,a.account_type,a.status,a.currency,CAST(COALESCE(SUM(CASE WHEN j.id IS NOT NULL AND e.side='credit' THEN e.amount_minor WHEN j.id IS NOT NULL THEN -e.amount_minor ELSE 0 END),0) AS SIGNED) AS balance_minor FROM ledger_accounts a LEFT JOIN ledger_entries e ON e.account_id=a.id LEFT JOIN journal_transactions j ON j.id=e.journal_transaction_id AND j.status='posted' WHERE a.owner_user_id=? GROUP BY a.id,a.account_number,a.account_type,a.status,a.currency ORDER BY a.created_at,a.id")
        .bind(user_id).fetch_all(pool).await.map_err(|_| db_error())?;
    rows.into_iter()
        .map(|r| {
            Ok(AccountView {
                id: r.try_get("id").map_err(|_| db_error())?,
                account_number: r.try_get("account_number").map_err(|_| db_error())?,
                account_type: r.try_get("account_type").map_err(|_| db_error())?,
                status: r.try_get("status").map_err(|_| db_error())?,
                currency: r.try_get("currency").map_err(|_| db_error())?,
                balance_minor: r.try_get("balance_minor").map_err(|_| db_error())?,
            })
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecentTransaction {
    reference: String,
    kind: String,
    status: String,
    amount_minor: i64,
    currency: String,
    memo: String,
    created_at: String,
    direction: String,
    source_last4: Option<String>,
    destination_last4: Option<String>,
}

async fn recent_transactions(
    pool: &MySqlPool,
    user_id: &str,
    limit: i64,
) -> ApiResult<Vec<RecentTransaction>> {
    let rows=sqlx::query("SELECT j.reference,j.kind,j.status,j.amount_minor,j.currency,j.memo,j.created_at,CASE WHEN mine.side='debit' THEN 'outgoing' WHEN mine.side='credit' THEN 'incoming' ELSE 'other' END AS direction,(SELECT RIGHT(a2.account_number,4) FROM ledger_entries e2 JOIN ledger_accounts a2 ON a2.id=e2.account_id WHERE e2.journal_transaction_id=j.id AND e2.side='debit' ORDER BY e2.id LIMIT 1) AS source_last4,(SELECT RIGHT(a3.account_number,4) FROM ledger_entries e3 JOIN ledger_accounts a3 ON a3.id=e3.account_id WHERE e3.journal_transaction_id=j.id AND e3.side='credit' ORDER BY e3.id LIMIT 1) AS destination_last4 FROM journal_transactions j JOIN ledger_entries mine ON mine.journal_transaction_id=j.id JOIN ledger_accounts own ON own.id=mine.account_id WHERE own.owner_user_id=? AND j.status='posted' ORDER BY j.created_at DESC,j.id DESC LIMIT ?")
        .bind(user_id).bind(limit).fetch_all(pool).await.map_err(|_|db_error())?;
    rows.into_iter()
        .map(|r| {
            let created: NaiveDateTime = r.try_get("created_at").map_err(|_| db_error())?;
            Ok(RecentTransaction {
                reference: r.try_get("reference").map_err(|_| db_error())?,
                kind: r.try_get("kind").map_err(|_| db_error())?,
                status: r.try_get("status").map_err(|_| db_error())?,
                amount_minor: r.try_get("amount_minor").map_err(|_| db_error())?,
                currency: r.try_get("currency").map_err(|_| db_error())?,
                memo: r.try_get("memo").map_err(|_| db_error())?,
                created_at: created.and_utc().to_rfc3339(),
                direction: r.try_get("direction").map_err(|_| db_error())?,
                source_last4: r.try_get("source_last4").ok(),
                destination_last4: r.try_get("destination_last4").ok(),
            })
        })
        .collect()
}

async fn dashboard(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let (user, _) = require_user(&state, &headers).await?;
    let accounts = user_accounts(&state.pool, &user.id).await?;
    let total: i64 = accounts
        .iter()
        .filter(|a| a.currency == "USD")
        .map(|a| a.balance_minor)
        .sum();
    let transactions = recent_transactions(&state.pool, &user.id, 10).await?;
    Ok(Json(
        json!({"accounts":accounts,"recentTransactions":transactions,"totalBalanceMinor":total}),
    ))
}
async fn accounts(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let (user, _) = require_user(&state, &headers).await?;
    Ok(Json(
        json!({"accounts":user_accounts(&state.pool,&user.id).await?}),
    ))
}

#[derive(Deserialize)]
struct StatementQuery {
    limit: Option<i64>,
    cursor: Option<String>,
}

async fn account_statement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(account_id): Path<String>,
    Query(query): Query<StatementQuery>,
) -> ApiResult<Json<Value>> {
    let (user, _) = require_user(&state, &headers).await?;
    let account = sqlx::query("SELECT account_number,account_type,status,currency FROM ledger_accounts WHERE id=? AND owner_user_id=? AND is_system=FALSE")
        .bind(&account_id)
        .bind(&user.id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| db_error())?
        .ok_or_else(|| ApiError::not_found("Account was not found."))?;
    let limit = query.limit.unwrap_or(100).clamp(1, 100);
    let mut cursor_dt: Option<NaiveDateTime> = None;
    let mut cursor_id: Option<String> = None;
    if let Some(token) = query.cursor {
        let raw = URL_SAFE_NO_PAD
            .decode(token)
            .map_err(|_| ApiError::bad_request("The statement cursor is invalid."))?;
        let value: Value = serde_json::from_slice(&raw)
            .map_err(|_| ApiError::bad_request("The statement cursor is invalid."))?;
        cursor_dt = value
            .get("createdAt")
            .and_then(Value::as_str)
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .map(|date| date.naive_utc());
        cursor_id = value.get("id").and_then(Value::as_str).map(str::to_owned);
        if cursor_dt.is_none() || cursor_id.is_none() {
            return Err(ApiError::bad_request("The statement cursor is invalid."));
        }
    }
    let rows = if let (Some(date), Some(id)) = (cursor_dt, cursor_id.as_ref()) {
        sqlx::query("SELECT j.id,j.reference,j.kind,j.status,e.amount_minor,j.currency,j.memo,j.created_at,CASE WHEN e.side='debit' THEN 'outgoing' ELSE 'incoming' END AS direction FROM journal_transactions j JOIN ledger_entries e ON e.journal_transaction_id=j.id JOIN ledger_accounts a ON a.id=e.account_id WHERE a.id=? AND a.owner_user_id=? AND a.is_system=FALSE AND j.status='posted' AND (j.created_at<? OR (j.created_at=? AND j.id<?)) ORDER BY j.created_at DESC,j.id DESC LIMIT ?")
            .bind(&account_id).bind(&user.id).bind(date).bind(date).bind(id).bind(limit+1).fetch_all(&state.pool).await.map_err(|_|db_error())?
    } else {
        sqlx::query("SELECT j.id,j.reference,j.kind,j.status,e.amount_minor,j.currency,j.memo,j.created_at,CASE WHEN e.side='debit' THEN 'outgoing' ELSE 'incoming' END AS direction FROM journal_transactions j JOIN ledger_entries e ON e.journal_transaction_id=j.id JOIN ledger_accounts a ON a.id=e.account_id WHERE a.id=? AND a.owner_user_id=? AND a.is_system=FALSE AND j.status='posted' ORDER BY j.created_at DESC,j.id DESC LIMIT ?")
            .bind(&account_id).bind(&user.id).bind(limit+1).fetch_all(&state.pool).await.map_err(|_|db_error())?
    };
    let more = rows.len() as i64 > limit;
    let mut entries = Vec::new();
    let mut next_cursor = None;
    for row in rows.into_iter().take(limit as usize) {
        let created_at: NaiveDateTime = row.try_get("created_at").map_err(|_| db_error())?;
        let id: String = row.try_get("id").map_err(|_| db_error())?;
        entries.push(json!({
            "reference":row.try_get::<String,_>("reference").map_err(|_|db_error())?,
            "kind":row.try_get::<String,_>("kind").map_err(|_|db_error())?,
            "status":row.try_get::<String,_>("status").map_err(|_|db_error())?,
            "amountMinor":row.try_get::<i64,_>("amount_minor").map_err(|_|db_error())?,
            "currency":row.try_get::<String,_>("currency").map_err(|_|db_error())?,
            "memo":row.try_get::<String,_>("memo").map_err(|_|db_error())?,
            "createdAt":created_at.and_utc().to_rfc3339(),
            "direction":row.try_get::<String,_>("direction").map_err(|_|db_error())?
        }));
        next_cursor = Some(
            URL_SAFE_NO_PAD.encode(
                serde_json::to_vec(&json!({"createdAt":created_at.and_utc().to_rfc3339(),"id":id}))
                    .map_err(|_| ApiError::internal())?,
            ),
        );
    }
    Ok(Json(json!({
        "account": {
            "accountNumber":account.try_get::<String,_>("account_number").map_err(|_|db_error())?,
            "type":account.try_get::<String,_>("account_type").map_err(|_|db_error())?,
            "status":account.try_get::<String,_>("status").map_err(|_|db_error())?,
            "currency":account.try_get::<String,_>("currency").map_err(|_|db_error())?
        },
        "transactions":entries,
        "nextCursor":if more {next_cursor} else {None::<String>}
    })))
}

#[derive(Deserialize)]
struct ActivityQuery {
    limit: Option<i64>,
    cursor: Option<String>,
}
async fn activity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ActivityQuery>,
) -> ApiResult<Json<Value>> {
    let (user, _) = require_user(&state, &headers).await?;
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let mut cursor_dt: Option<NaiveDateTime> = None;
    let mut cursor_id: Option<String> = None;
    if let Some(token) = query.cursor {
        let raw = URL_SAFE_NO_PAD
            .decode(token)
            .map_err(|_| ApiError::bad_request("The activity cursor is invalid."))?;
        let value: Value = serde_json::from_slice(&raw)
            .map_err(|_| ApiError::bad_request("The activity cursor is invalid."))?;
        cursor_dt = value
            .get("createdAt")
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.naive_utc());
        cursor_id = value.get("id").and_then(Value::as_str).map(str::to_owned);
        if cursor_dt.is_none() || cursor_id.is_none() {
            return Err(ApiError::bad_request("The activity cursor is invalid."));
        }
    }
    let rows = if let (Some(dt), Some(id)) = (cursor_dt, cursor_id.as_ref()) {
        sqlx::query("SELECT j.id,j.reference,j.kind,j.status,j.amount_minor,j.currency,j.memo,j.created_at,CASE WHEN e.side='debit' THEN 'outgoing' ELSE 'incoming' END AS direction FROM journal_transactions j JOIN ledger_entries e ON e.journal_transaction_id=j.id JOIN ledger_accounts a ON a.id=e.account_id WHERE a.owner_user_id=? AND j.status='posted' AND (j.created_at < ? OR (j.created_at=? AND j.id<?)) ORDER BY j.created_at DESC,j.id DESC LIMIT ?")
            .bind(&user.id).bind(dt).bind(dt).bind(id).bind(limit+1).fetch_all(&state.pool).await.map_err(|_|db_error())?
    } else {
        sqlx::query("SELECT j.id,j.reference,j.kind,j.status,j.amount_minor,j.currency,j.memo,j.created_at,CASE WHEN e.side='debit' THEN 'outgoing' ELSE 'incoming' END AS direction FROM journal_transactions j JOIN ledger_entries e ON e.journal_transaction_id=j.id JOIN ledger_accounts a ON a.id=e.account_id WHERE a.owner_user_id=? AND j.status='posted' ORDER BY j.created_at DESC,j.id DESC LIMIT ?")
            .bind(&user.id).bind(limit+1).fetch_all(&state.pool).await.map_err(|_|db_error())?
    };
    let more = rows.len() as i64 > limit;
    let selected = rows.into_iter().take(limit as usize).collect::<Vec<_>>();
    let mut items = Vec::new();
    let mut next = None;
    for row in selected {
        let dt: NaiveDateTime = row.try_get("created_at").map_err(|_| db_error())?;
        let item = json!({"reference":row.try_get::<String,_>("reference").map_err(|_|db_error())?,"kind":row.try_get::<String,_>("kind").map_err(|_|db_error())?,"status":row.try_get::<String,_>("status").map_err(|_|db_error())?,"amountMinor":row.try_get::<i64,_>("amount_minor").map_err(|_|db_error())?,"currency":row.try_get::<String,_>("currency").map_err(|_|db_error())?,"memo":row.try_get::<String,_>("memo").map_err(|_|db_error())?,"createdAt":dt.and_utc().to_rfc3339(),"direction":row.try_get::<String,_>("direction").map_err(|_|db_error())?});
        next=Some(URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json!({"createdAt":dt.and_utc().to_rfc3339(),"id":row.try_get::<String,_>("id").map_err(|_|db_error())?})).map_err(|_|ApiError::internal())?));
        items.push(item);
    }
    Ok(Json(
        json!({"transactions":items,"nextCursor":if more {next} else {None::<String>}}),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferRequest {
    source_account_id: String,
    recipient_account_number: String,
    amount_minor: i64,
    memo: Option<String>,
    idempotency_key: String,
}

async fn transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<TransferRequest>,
) -> ApiResult<Json<Value>> {
    let (user, claims) = require_user(&state, &headers).await?;
    require_csrf(&headers, &claims)?;
    if input.idempotency_key.trim().is_empty() || input.idempotency_key.len() > 128 {
        return Err(ApiError::bad_request(
            "Provide an idempotency key of at most 128 characters.",
        ));
    }
    validate_amount(input.amount_minor).map_err(ApiError::bad_request)?;
    if input.memo.as_ref().is_some_and(|m| m.len() > 240) {
        return Err(ApiError::bad_request(
            "Memo must be 240 characters or fewer.",
        ));
    }
    let recipient_number = input.recipient_account_number.trim().to_uppercase();
    if recipient_number.len() < 6 || recipient_number.len() > 32 {
        return Err(ApiError::bad_request(
            "Enter a valid recipient account number.",
        ));
    }
    let memo = input.memo.as_deref().unwrap_or("").trim();
    let mut tx = state.pool.begin().await.map_err(|_| db_error())?;
    // Serialize per-user transfer attempts: this closes the race between duplicate idempotency lookups.
    sqlx::query("SELECT id FROM users WHERE id=? FOR UPDATE")
        .bind(&user.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| db_error())?;
    if let Some(existing)=sqlx::query("SELECT j.reference,j.amount_minor,j.currency,j.memo,j.created_at,(SELECT e.account_id FROM ledger_entries e WHERE e.journal_transaction_id=j.id AND e.side='debit' ORDER BY e.id LIMIT 1) AS source_id,(SELECT a.account_number FROM ledger_entries e JOIN ledger_accounts a ON a.id=e.account_id WHERE e.journal_transaction_id=j.id AND e.side='credit' ORDER BY e.id LIMIT 1) AS destination_number FROM journal_transactions j WHERE j.created_by_user_id=? AND j.idempotency_key=?")
        .bind(&user.id).bind(&input.idempotency_key).fetch_optional(&mut *tx).await.map_err(|_|db_error())? {
        let same_payload=existing.try_get::<i64,_>("amount_minor").map_err(|_|db_error())?==input.amount_minor
            && existing.try_get::<String,_>("source_id").map_err(|_|db_error())?==input.source_account_id
            && existing.try_get::<String,_>("destination_number").map_err(|_|db_error())?.eq_ignore_ascii_case(&recipient_number)
            && existing.try_get::<String,_>("memo").map_err(|_|db_error())?==memo;
        if !same_payload { return Err(ApiError::conflict("This idempotency key has already been used for a different transfer.")); }
        let dt:NaiveDateTime=existing.try_get("created_at").map_err(|_|db_error())?;
        return Ok(Json(json!({"transfer":{"reference":existing.try_get::<String,_>("reference").map_err(|_|db_error())?,"status":"posted","amountMinor":existing.try_get::<i64,_>("amount_minor").map_err(|_|db_error())?,"currency":existing.try_get::<String,_>("currency").map_err(|_|db_error())?,"memo":existing.try_get::<String,_>("memo").map_err(|_|db_error())?,"createdAt":dt.and_utc().to_rfc3339(),"idempotentReplay":true}})));
    }
    // Discover IDs without locks, then acquire every account lock in canonical order.
    let source_id: String = sqlx::query("SELECT id FROM ledger_accounts WHERE id=?")
        .bind(&input.source_account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| db_error())?
        .ok_or_else(|| ApiError::not_found("Source account was not found."))?
        .try_get("id")
        .map_err(|_| db_error())?;
    let recipient_id: String = sqlx::query("SELECT id FROM ledger_accounts WHERE account_number=?")
        .bind(&recipient_number)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| db_error())?
        .ok_or_else(|| ApiError::not_found("Recipient account was not found."))?
        .try_get("id")
        .map_err(|_| db_error())?;
    if source_id == recipient_id {
        return Err(ApiError::bad_request(
            "Choose an account belonging to another portfolio user.",
        ));
    }
    let mut ids = vec![source_id.clone(), recipient_id.clone()];
    ids.sort();
    for id in &ids {
        sqlx::query("SELECT id FROM ledger_accounts WHERE id=? FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| db_error())?;
    }
    let source_row = sqlx::query(
        "SELECT id,owner_user_id,account_number,status,currency FROM ledger_accounts WHERE id=?",
    )
    .bind(&source_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| db_error())?;
    let recipient_row = sqlx::query(
        "SELECT id,owner_user_id,account_number,status,currency FROM ledger_accounts WHERE id=?",
    )
    .bind(&recipient_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| db_error())?;
    let source_owner: Option<String> = source_row
        .try_get("owner_user_id")
        .map_err(|_| db_error())?;
    let recipient_owner: Option<String> = recipient_row
        .try_get("owner_user_id")
        .map_err(|_| db_error())?;
    if source_owner.as_deref() != Some(&user.id) {
        return Err(ApiError::forbidden(
            "You do not have access to the source account.",
        ));
    }
    if source_id == recipient_id
        || recipient_owner.is_none()
        || recipient_owner.as_deref() == Some(&user.id)
    {
        return Err(ApiError::bad_request(
            "Choose an account belonging to another portfolio user.",
        ));
    }
    let source_status: String = source_row.try_get("status").map_err(|_| db_error())?;
    let recipient_status: String = recipient_row.try_get("status").map_err(|_| db_error())?;
    if source_status != "active" || recipient_status != "active" {
        return Err(ApiError::conflict(
            "Transfers require both accounts to be active.",
        ));
    }
    let currency: String = source_row.try_get("currency").map_err(|_| db_error())?;
    let recipient_currency: String = recipient_row.try_get("currency").map_err(|_| db_error())?;
    if currency != "USD" || recipient_currency != currency {
        return Err(ApiError::bad_request(
            "Transfers are currently available only between USD accounts.",
        ));
    }
    let source_balance:i64=sqlx::query("SELECT CAST(COALESCE(SUM(CASE WHEN e.side='credit' THEN e.amount_minor ELSE -e.amount_minor END),0) AS SIGNED) AS balance FROM ledger_entries e JOIN journal_transactions j ON j.id=e.journal_transaction_id WHERE e.account_id=? AND j.status='posted'")
        .bind(&source_id).fetch_one(&mut *tx).await.map_err(|_|db_error())?.try_get("balance").map_err(|_|db_error())?;
    if source_balance < input.amount_minor {
        return Err(ApiError::conflict(
            "There are not enough available synthetic funds in this account.",
        ));
    }
    let sent_today:i64=sqlx::query("SELECT CAST(COALESCE(SUM(j.amount_minor),0) AS SIGNED) AS sent FROM journal_transactions j JOIN ledger_entries e ON e.journal_transaction_id=j.id WHERE j.created_by_user_id=? AND j.kind='internal_transfer' AND e.side='debit' AND e.account_id=? AND j.created_at >= UTC_DATE() AND j.status='posted'")
        .bind(&user.id).bind(&source_id).fetch_one(&mut *tx).await.map_err(|_|db_error())?.try_get("sent").map_err(|_|db_error())?;
    let single = setting_amount(&mut *tx, "single_transfer_limit_minor", 500_000).await?;
    let daily = setting_amount(&mut *tx, "daily_transfer_limit_minor", 1_000_000).await?;
    validate_transfer_limits(input.amount_minor, single, daily, sent_today)
        .map_err(|m| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "transfer_limit", m))?;
    let reference = format!(
        "TR-{}",
        Uuid::new_v4().simple().to_string()[..20].to_uppercase()
    );
    let postings = [
        (source_id.as_str(), Side::Debit, input.amount_minor),
        (recipient_id.as_str(), Side::Credit, input.amount_minor),
    ];
    if let Err(error) = insert_journal(
        &mut tx,
        &reference,
        "internal_transfer",
        input.amount_minor,
        &currency,
        memo,
        Some(&user.id),
        Some(&input.idempotency_key),
        &postings,
    )
    .await
    {
        if matches!(error.status, StatusCode::INTERNAL_SERVER_ERROR) {
            return Err(error);
        }
        return Err(error);
    }
    append_audit(&mut tx,Some(&user.id),"transfer.posted","transaction",Some(&reference),json!({"amountMinor":input.amount_minor,"currency":currency,"sourceAccountLast4":source_row.try_get::<String,_>("account_number").map_err(|_|db_error())?.chars().rev().take(4).collect::<String>().chars().rev().collect::<String>(),"destinationAccountLast4":recipient_number.chars().rev().take(4).collect::<String>().chars().rev().collect::<String>()})).await?;
    tx.commit().await.map_err(|_| db_error())?;
    Ok(Json(
        json!({"transfer":{"reference":reference,"status":"posted","amountMinor":input.amount_minor,"currency":currency,"memo":memo,"idempotentReplay":false}}),
    ))
}

async fn security_center(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let (user, claims) = require_user(&state, &headers).await?;
    let rows=sqlx::query("SELECT event_type,entity_type,created_at FROM audit_events WHERE actor_user_id=? AND (event_type LIKE 'auth.%' OR event_type LIKE 'security.%' OR event_type LIKE 'transfer.%') ORDER BY created_at DESC LIMIT 30")
        .bind(&user.id).fetch_all(&state.pool).await.map_err(|_|db_error())?;
    let events:Vec<Value>=rows.into_iter().map(|r| {
        let dt:NaiveDateTime=r.try_get("created_at").unwrap_or_else(|_|Utc::now().naive_utc());
        json!({"type":r.try_get::<String,_>("event_type").unwrap_or_default(),"entityType":r.try_get::<String,_>("entity_type").unwrap_or_default(),"createdAt":dt.and_utc().to_rfc3339()})
    }).collect();
    let sessions=sqlx::query("SELECT created_at,expires_at FROM user_sessions WHERE user_id=? AND revoked_at IS NULL AND expires_at>UTC_TIMESTAMP(6) ORDER BY created_at DESC")
        .bind(&user.id).fetch_all(&state.pool).await.map_err(|_|db_error())?;
    let sessions:Vec<Value>=sessions.into_iter().map(|r| {
        let created:NaiveDateTime=r.try_get("created_at").unwrap_or_else(|_|Utc::now().naive_utc()); let expires:NaiveDateTime=r.try_get("expires_at").unwrap_or_else(|_|Utc::now().naive_utc());
        json!({"current":expires.and_utc().timestamp() as usize==claims.exp,"createdAt":created.and_utc().to_rfc3339(),"expiresAt":expires.and_utc().to_rfc3339()})
    }).collect();
    Ok(Json(json!({"events":events,"sessions":sessions})))
}

async fn admin_user(state: &AppState, headers: &HeaderMap) -> ApiResult<User> {
    let (user, _) = require_user(state, headers).await?;
    if user.role != "admin" {
        return Err(ApiError::forbidden("Administrator access is required."));
    }
    Ok(user)
}
async fn admin_overview(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let _ = admin_user(&state, &headers).await?;
    let users: i64 = sqlx::query("SELECT COUNT(*) AS n FROM users")
        .fetch_one(&state.pool)
        .await
        .map_err(|_| db_error())?
        .try_get("n")
        .map_err(|_| db_error())?;
    let accounts: i64 =
        sqlx::query("SELECT COUNT(*) AS n FROM ledger_accounts WHERE is_system=FALSE")
            .fetch_one(&state.pool)
            .await
            .map_err(|_| db_error())?
            .try_get("n")
            .map_err(|_| db_error())?;
    let transfers:i64=sqlx::query("SELECT COUNT(*) AS n FROM journal_transactions WHERE kind='internal_transfer' AND status='posted'").fetch_one(&state.pool).await.map_err(|_|db_error())?.try_get("n").map_err(|_|db_error())?;
    let frozen: i64 =
        sqlx::query("SELECT COUNT(*) AS n FROM ledger_accounts WHERE status='frozen'")
            .fetch_one(&state.pool)
            .await
            .map_err(|_| db_error())?
            .try_get("n")
            .map_err(|_| db_error())?;
    Ok(Json(
        json!({"users":users,"accounts":accounts,"postedTransfers":transfers,"frozenAccounts":frozen,"disclosure":"Portfolio-only synthetic funds; no external banking network."}),
    ))
}
async fn admin_accounts(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let _ = admin_user(&state, &headers).await?;
    let rows=sqlx::query("SELECT a.id,a.account_number,a.account_type,a.status,a.currency,u.display_name,CAST(COALESCE(SUM(CASE WHEN j.id IS NOT NULL AND e.side='credit' THEN e.amount_minor WHEN j.id IS NOT NULL THEN -e.amount_minor ELSE 0 END),0) AS SIGNED) AS balance_minor FROM ledger_accounts a LEFT JOIN users u ON u.id=a.owner_user_id LEFT JOIN ledger_entries e ON e.account_id=a.id LEFT JOIN journal_transactions j ON j.id=e.journal_transaction_id AND j.status='posted' WHERE a.is_system=FALSE GROUP BY a.id,a.account_number,a.account_type,a.status,a.currency,u.display_name ORDER BY a.created_at DESC LIMIT 500").fetch_all(&state.pool).await.map_err(|_|db_error())?;
    let items:Vec<Value>=rows.into_iter().map(|r|json!({"id":r.try_get::<String,_>("id").unwrap_or_default(),"accountNumber":r.try_get::<String,_>("account_number").unwrap_or_default(),"type":r.try_get::<String,_>("account_type").unwrap_or_default(),"status":r.try_get::<String,_>("status").unwrap_or_default(),"currency":r.try_get::<String,_>("currency").unwrap_or_default(),"ownerName":r.try_get::<Option<String>,_>("display_name").unwrap_or(None),"balanceMinor":r.try_get::<i64,_>("balance_minor").unwrap_or(0)})).collect();
    Ok(Json(json!({"accounts":items})))
}
async fn set_account_status(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
    status: &str,
) -> ApiResult<Response> {
    let admin = admin_user(state, headers).await?;
    let (_, claims) = require_user(state, headers).await?;
    require_csrf(headers, &claims)?;
    let mut tx = state.pool.begin().await.map_err(|_| db_error())?;
    let result=sqlx::query("UPDATE ledger_accounts SET status=? WHERE id=? AND is_system=FALSE AND status IN ('active','frozen')").bind(status).bind(id).execute(&mut *tx).await.map_err(|_|db_error())?;
    if result.rows_affected() != 1 {
        return Err(ApiError::not_found(
            "Account was not found or cannot be changed.",
        ));
    }
    append_audit(
        &mut tx,
        Some(&admin.id),
        if status == "frozen" {
            "admin.account_frozen"
        } else {
            "admin.account_unfrozen"
        },
        "account",
        Some(id),
        json!({"newStatus":status}),
    )
    .await?;
    tx.commit().await.map_err(|_| db_error())?;
    Ok(Json(json!({"account":{"id":id,"status":status}})).into_response())
}
async fn admin_freeze(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    set_account_status(&state, &headers, &id, "frozen").await
}
async fn admin_unfreeze(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    set_account_status(&state, &headers, &id, "active").await
}
async fn admin_audit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ = admin_user(&state, &headers).await?;
    let limit = params
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(100)
        .clamp(1, 500);
    let rows=sqlx::query("SELECT id,actor_user_id,event_type,entity_type,entity_id,details_json,created_at FROM audit_events ORDER BY created_at DESC,id DESC LIMIT ?").bind(limit).fetch_all(&state.pool).await.map_err(|_|db_error())?;
    let events:Vec<Value>=rows.into_iter().map(|r|{let dt:NaiveDateTime=r.try_get("created_at").unwrap_or_else(|_|Utc::now().naive_utc());json!({"id":r.try_get::<String,_>("id").unwrap_or_default(),"actorUserId":r.try_get::<Option<String>,_>("actor_user_id").unwrap_or(None),"eventType":r.try_get::<String,_>("event_type").unwrap_or_default(),"entityType":r.try_get::<String,_>("entity_type").unwrap_or_default(),"entityId":r.try_get::<Option<String>,_>("entity_id").unwrap_or(None),"details":r.try_get::<Value,_>("details_json").unwrap_or(Value::Null),"createdAt":dt.and_utc().to_rfc3339()})}).collect();
    Ok(Json(json!({"events":events})))
}

#[cfg(test)]
mod auth_jwt_tests {
    use super::*;

    #[test]
    fn administrator_role_requires_allowlisted_platform_identity() {
        assert_eq!(
            app_role_for_identity("admin@example.test", None),
            "customer"
        );
        assert_eq!(
            app_role_for_identity("admin@example.test", Some("  ")),
            "customer"
        );
        assert_eq!(
            app_role_for_identity("Admin@Example.Test", Some("admin@example.test")),
            "admin"
        );
        assert_eq!(
            app_role_for_identity("other@example.test", Some("admin@example.test")),
            "customer"
        );
    }

    #[test]
    fn hs256_session_validation_checks_signature_expiry_and_project() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as usize;
        let claims = SessionClaims {
            app_id: "project-a".into(),
            open_id: "platform-user".into(),
            iat: now,
            exp: now + 300,
            jti: Uuid::new_v4().to_string(),
            csrf: "csrf-random-value".into(),
            aegis_session: true,
        };
        let secret = b"unit-test-only-secret";
        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(secret),
        )
        .unwrap();
        let mut validation = Validation::new(Algorithm::HS256);
        validation.required_spec_claims = ["exp", "iat"]
            .iter()
            .map(|claim| claim.to_string())
            .collect();
        let decoded =
            decode::<SessionClaims>(&token, &DecodingKey::from_secret(secret), &validation)
                .unwrap();
        assert!(validate_claims_for_project(&decoded.claims, "project-a", now).is_ok());
        assert!(decode::<SessionClaims>(
            &token,
            &DecodingKey::from_secret(b"wrong-secret"),
            &validation
        )
        .is_err());
        assert!(validate_claims_for_project(&decoded.claims, "project-b", now).is_err());

        let mut expired = claims;
        expired.exp = now.saturating_sub(120);
        expired.iat = now.saturating_sub(300);
        let expired_token = encode(
            &Header::new(Algorithm::HS256),
            &expired,
            &EncodingKey::from_secret(secret),
        )
        .unwrap();
        assert!(decode::<SessionClaims>(
            &expired_token,
            &DecodingKey::from_secret(secret),
            &validation
        )
        .is_err());
    }

    #[test]
    fn gateway_csrf_is_a_stable_hmac_bound_to_the_session_token() {
        assert_eq!(
            gateway_csrf("unit-test-secret", "gateway-jwt"),
            "b3f86273be4398b043c86b2a4edf2f19cc2aa4543b9db476c89990f3f857e062"
        );
        assert_ne!(
            gateway_csrf("unit-test-secret", "gateway-jwt"),
            gateway_csrf("unit-test-secret", "different-jwt")
        );
        assert_eq!(
            gateway_csrf(&"x".repeat(80), "long-key-token"),
            "197b2bcfe70d696dd8c231f913c1d27ca1b2bb8fe5a004cb6a9ff6f2b2f263cd"
        );
    }

    #[test]
    fn mutation_origin_validation_requires_matching_scheme_host_and_port() {
        let mut headers = HeaderMap::new();
        headers.insert("origin", HeaderValue::from_static("https://bank.example"));
        headers.insert("host", HeaderValue::from_static("bank.example"));
        assert!(validate_same_origin(&headers).is_ok());

        headers.insert("host", HeaderValue::from_static("attacker.example"));
        assert!(validate_same_origin(&headers).is_err());

        headers.insert("host", HeaderValue::from_static("bank.example"));
        headers.insert("x-forwarded-proto", HeaderValue::from_static("http"));
        assert!(validate_same_origin(&headers).is_err());
    }

    #[test]
    fn origin_validation_rejects_paths_queries_and_non_web_schemes() {
        for origin in [
            "https://bank.example/account",
            "https://bank.example/?next=https://attacker.example",
            "javascript://bank.example",
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("origin", HeaderValue::from_static(origin));
            headers.insert("host", HeaderValue::from_static("bank.example"));
            assert!(
                origin_url(&headers).is_err(),
                "accepted invalid origin: {origin}"
            );
        }
    }

    #[test]
    fn oauth_state_round_trips_the_callback_and_nonce_as_one_state_value() {
        let state = OAuthState {
            redirect_uri: "https://bank.example/api/auth/callback".into(),
            nonce: "one-time-test-nonce".into(),
        };
        let encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&state).unwrap());
        let decoded_bytes = URL_SAFE_NO_PAD.decode(&encoded).unwrap();
        let decoded: OAuthState = serde_json::from_slice(&decoded_bytes).unwrap();
        assert_eq!(decoded.redirect_uri, state.redirect_uri);
        assert_eq!(decoded.nonce, state.nonce);
        assert_ne!(hash_hex(&encoded), hash_hex(&(encoded + "tampered")));
    }
}
