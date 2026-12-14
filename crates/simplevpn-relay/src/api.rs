use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use simplevpn_core::auth::{CreateKeyRequest, KeyEntry, ROLE_ADMIN, ROLE_USER};

use crate::key_store::{KeyError, KeyStore};
use crate::session::SessionManager;

#[derive(Clone)]
pub struct ApiState {
    pub key_store: Arc<KeyStore>,
    pub sessions: Arc<SessionManager>,
    pub start_time: Instant,
    pub listen_port: u16,
    pub tun_name: String,
}

const MAX_API_BODY_BYTES: usize = 64 * 1024;

#[derive(Debug, Deserialize)]
pub struct VerifyBody {
    pub key: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorBody {
    error: String,
}

fn json_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(ErrorBody { error: msg.into() })).into_response()
}

pub fn build_router(state: ApiState) -> Router {
    let admin_routes = Router::new()
        .route(
            "/api/v1/admin/keys",
            get(handle_list_keys).post(handle_create_key),
        )
        .route(
            "/api/v1/keys",
            get(handle_list_keys).post(handle_create_key),
        )
        .route("/api/v1/admin/keys/{id}/toggle", put(handle_toggle_key))
        .route(
            "/api/v1/admin/keys/{id}",
            put(handle_toggle_key).delete(handle_delete_key),
        )
        .route("/api/v1/keys/{id}/toggle", put(handle_toggle_key))
        .route(
            "/api/v1/keys/{id}",
            put(handle_toggle_key).delete(handle_delete_key),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), require_admin));

    Router::new()
        .route("/api/v1/status", get(handle_status))
        .route(
            "/api/v1/auth/verify",
            get(handle_verify).post(handle_verify),
        )
        .merge(admin_routes)
        .layer(DefaultBodyLimit::max(MAX_API_BODY_BYTES))
        .with_state(state)
}

fn extract_bearer(headers: &HeaderMap) -> Result<&str, &'static str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing authorization header")?;

    let (scheme, token) = raw
        .split_once(' ')
        .ok_or("invalid authorization format, expected Bearer <token>")?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Err("invalid authorization format, expected Bearer <token>");
    }
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("empty bearer token");
    }
    Ok(trimmed)
}

async fn require_admin(State(state): State<ApiState>, req: Request<Body>, next: Next) -> Response {
    let token = match extract_bearer(req.headers()) {
        Ok(t) => t,
        Err(msg) => return json_error(StatusCode::UNAUTHORIZED, msg),
    };

    let entry = match state.key_store.authenticate_key(token) {
        Ok(e) => e,
        Err(_) => return json_error(StatusCode::UNAUTHORIZED, "invalid or revoked admin key"),
    };

    if entry.role != ROLE_ADMIN {
        return json_error(
            StatusCode::FORBIDDEN,
            "admin master key privileges required",
        );
    }

    next.run(req).await
}

async fn handle_status(State(state): State<ApiState>) -> Response {
    let (rx, tx) = state.sessions.totals();
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "status": "running",
        "uptimeSeconds": state.start_time.elapsed().as_secs(),
        "listenPort": state.listen_port,
        "tunDevice": state.tun_name,
        "activeSessions": state.sessions.active_count(),
        "totalRxBytes": rx,
        "totalTxBytes": tx,
    }))
    .into_response()
}

async fn handle_verify(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Option<Json<VerifyBody>>,
) -> Response {
    let key = extract_bearer(&headers)
        .ok()
        .map(ToString::to_string)
        .or_else(|| {
            body.and_then(|Json(b)| b.key)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });

    let Some(key) = key else {
        return json_error(StatusCode::BAD_REQUEST, "missing Bearer token or body key");
    };

    match state.key_store.authenticate_key(&key) {
        Ok(entry) => Json(json!({
            "valid": true,
            "id": entry.id,
            "name": entry.name,
            "description": entry.description,
            "role": entry.role,
            "status": entry.status,
            "active": entry.active,
            "isAdmin": entry.is_admin(),
        }))
        .into_response(),
        Err(err) => Json(json!({
            "valid": false,
            "error": err.to_string(),
            "isAdmin": false,
        }))
        .into_response(),
    }
}

async fn handle_list_keys(State(state): State<ApiState>) -> Response {
    let keys: Vec<KeyEntry> = state
        .key_store
        .list()
        .into_iter()
        .map(|mut entry| {
            entry.is_online = state.sessions.is_key_online(&entry.key);
            entry
        })
        .collect();
    Json(keys).into_response()
}

async fn handle_create_key(
    State(state): State<ApiState>,
    Json(req): Json<CreateKeyRequest>,
) -> Response {
    let name = if !req.name.trim().is_empty() {
        req.name.trim()
    } else {
        req.description.trim()
    };
    if name.is_empty() {
        return json_error(
            StatusCode::BAD_REQUEST,
            "name or description field cannot be empty",
        );
    }

    let role = if req.role.eq_ignore_ascii_case(ROLE_ADMIN) {
        ROLE_ADMIN
    } else {
        ROLE_USER
    };

    match state.key_store.create(
        name,
        (!req.description.trim().is_empty()).then_some(req.description.trim()),
        role,
        req.expires_in_days,
    ) {
        Ok(entry) => (StatusCode::CREATED, Json(entry)).into_response(),
        Err(err) => json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

async fn handle_toggle_key(State(state): State<ApiState>, Path(id): Path<String>) -> Response {
    match state.key_store.toggle(&id) {
        Ok(entry) => {
            if !entry.active {
                state.sessions.remove_by_key(&entry.key);
            }
            Json(entry).into_response()
        }
        Err(KeyError::NotFound) => json_error(StatusCode::NOT_FOUND, "key not found"),
        Err(err) => json_error(StatusCode::BAD_REQUEST, err.to_string()),
    }
}

async fn handle_delete_key(State(state): State<ApiState>, Path(id): Path<String>) -> Response {
    match state.key_store.delete(&id) {
        Ok(key) => {
            state.sessions.remove_by_key(&key);
            Json(json!({
                "success": true,
                "message": "key deleted successfully",
            }))
            .into_response()
        }
        Err(KeyError::NotFound) => json_error(StatusCode::NOT_FOUND, "key not found"),
        Err(err) => json_error(StatusCode::BAD_REQUEST, err.to_string()),
    }
}
