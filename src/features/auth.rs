use crate::{ApiError, AppState};
use argon2::{
    password_hash::{PasswordHash, PasswordVerifier},
    Argon2,
};
use axum::{
    extract::{Extension, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use christmas_greetings::store::AuthSession;
use congratis_domain::is_valid_secret as domain_is_valid_secret;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::env;

const SESSION_COOKIE: &str = "congratis_session";
const CSRF_COOKIE: &str = "congratis_csrf";
const PARTICIPANT_TTL: i64 = 60 * 60 * 24 * 30;
const ADMIN_TTL: i64 = 60 * 60 * 8;

#[derive(Deserialize)]
pub(crate) struct ParticipantExchange {
    token: String,
}
#[derive(Deserialize)]
pub(crate) struct AdminLogin {
    username: String,
    password: String,
}
#[derive(Serialize)]
pub(crate) struct MeResponse {
    subject_id: String,
    role: String,
    csrf_token: String,
}
pub(crate) fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub(crate) fn is_valid_secret(value: &str) -> bool {
    domain_is_valid_secret(value)
}
pub(crate) fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let (key, value) = part.trim().split_once('=')?;
            (key == name).then(|| value.to_owned())
        })
}
fn secure_suffix(state: &AppState) -> &'static str {
    if state.cookie_secure {
        "; Secure"
    } else {
        ""
    }
}
fn issue_cookies(response: &mut Response, state: &AppState, session: &str, csrf: &str, ttl: i64) {
    let headers = response.headers_mut();
    let session_cookie = format!(
        "{SESSION_COOKIE}={session}; Path=/; Max-Age={ttl}; HttpOnly; SameSite=Strict{}",
        secure_suffix(state)
    );
    let csrf_cookie = format!(
        "{CSRF_COOKIE}={csrf}; Path=/; Max-Age={ttl}; SameSite=Strict{}",
        secure_suffix(state)
    );
    if let Ok(v) = HeaderValue::from_str(&session_cookie) {
        headers.append(header::SET_COOKIE, v);
    }
    if let Ok(v) = HeaderValue::from_str(&csrf_cookie) {
        headers.append(header::SET_COOKIE, v);
    }
}
fn clear_cookies(response: &mut Response, state: &AppState) {
    for value in [
        format!(
            "{SESSION_COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict{}",
            secure_suffix(state)
        ),
        format!(
            "{CSRF_COOKIE}=; Path=/; Max-Age=0; SameSite=Strict{}",
            secure_suffix(state)
        ),
    ] {
        if let Ok(v) = HeaderValue::from_str(&value) {
            response.headers_mut().append(header::SET_COOKIE, v);
        }
    }
}
async fn authenticated(state: &AppState, headers: &HeaderMap) -> Result<AuthSession, ApiError> {
    let raw = cookie_value(headers, SESSION_COOKIE).ok_or(ApiError::new(
        StatusCode::UNAUTHORIZED,
        "Требуется авторизация",
    ))?;
    if !is_valid_secret(&raw) {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Недействительная сессия",
        ));
    }
    let session = state
        .store
        .get_auth_session(&digest(&raw))
        .await
        .map_err(|e| {
            tracing::error!(?e, "session lookup failed");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка проверки сессии")
        })?
        .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Сессия не найдена"))?;
    if session.revoked {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Сессия отозвана"));
    }
    if session.expires_at <= chrono::Utc::now().timestamp() {
        let _ = state.store.revoke_auth_session(&session.id).await;
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Сессия истекла"));
    }
    Ok(session)
}

pub(crate) async fn require_session(
    State(state): State<AppState>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let headers = request.headers().clone();
    match authenticated(&state, &headers).await {
        Ok(session) => {
            request.extensions_mut().insert(session);
            next.run(request).await
        }
        Err(error) => error.into_response(),
    }
}
pub(crate) fn verify_csrf(headers: &HeaderMap, session: &AuthSession) -> Result<(), ApiError> {
    let cookie = cookie_value(headers, CSRF_COOKIE).ok_or(ApiError::new(
        StatusCode::FORBIDDEN,
        "Отсутствует CSRF cookie",
    ))?;
    let supplied = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::new(
            StatusCode::FORBIDDEN,
            "Отсутствует CSRF token",
        ))?;
    if cookie != supplied || digest(supplied) != session.csrf_hash {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Некорректный CSRF token",
        ));
    }
    Ok(())
}
async fn new_session(
    state: &AppState,
    subject_id: String,
    role: &str,
    campaign_id: Option<String>,
    ttl: i64,
) -> Result<(String, String), ApiError> {
    let raw_session = random_secret();
    let raw_csrf = random_secret();
    let now = chrono::Utc::now().timestamp();
    let session = AuthSession {
        id: digest(&raw_session),
        subject_id,
        role: role.to_owned(),
        csrf_hash: digest(&raw_csrf),
        created_at: now,
        expires_at: now + ttl,
        revoked: false,
        campaign_id,
    };
    state
        .store
        .create_auth_session(&session)
        .await
        .map_err(|e| {
            tracing::error!(?e, "session creation failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось создать сессию",
            )
        })?;
    Ok((raw_session, raw_csrf))
}

pub(crate) async fn participant_exchange(
    State(state): State<AppState>,
    Json(payload): Json<ParticipantExchange>,
) -> Result<Response, ApiError> {
    let token = payload.token.trim();
    if !is_valid_secret(token) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректное приглашение",
        ));
    }
    let (ornament, campaign_id) = state
        .store
        .activate_invitation(&digest(token))
        .await
        .map_err(|e| {
            tracing::error!(?e, "invitation activation failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Ошибка активации приглашения",
            )
        })?
        .ok_or(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение недействительно или уже использовано",
        ))?;
    let (session, csrf) = match new_session(
        &state,
        ornament.to_string(),
        "participant",
        Some(campaign_id.clone()),
        PARTICIPANT_TTL,
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            if let Err(rollback_error) = state
                .store
                .rollback_invitation_activation(&digest(token))
                .await
            {
                tracing::error!(
                    ?rollback_error,
                    "failed to roll back invitation activation after session creation error"
                );
            }
            return Err(error);
        }
    };
    let mut response = (
        StatusCode::OK,
        Json(MeResponse {
            subject_id: ornament.to_string(),
            role: "participant".into(),
            csrf_token: csrf.clone(),
        }),
    )
        .into_response();
    issue_cookies(&mut response, &state, &session, &csrf, PARTICIPANT_TTL);
    Ok(response)
}
pub(crate) async fn admin_login(
    State(state): State<AppState>,
    Json(payload): Json<AdminLogin>,
) -> Result<Response, ApiError> {
    let username = env::var("ADMIN_USERNAME").unwrap_or_default();
    let encoded_hash = env::var("ADMIN_PASSWORD_HASH").unwrap_or_default();
    if username.is_empty() || encoded_hash.is_empty() || payload.username != username {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Неверный логин или пароль",
        ));
    }
    let parsed = PasswordHash::new(&encoded_hash).map_err(|_| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Некорректная конфигурация пароля администратора",
        )
    })?;
    if Argon2::default()
        .verify_password(payload.password.as_bytes(), &parsed)
        .is_err()
    {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Неверный логин или пароль",
        ));
    }
    let (session, csrf) = new_session(&state, username, "admin", None, ADMIN_TTL).await?;
    let mut response = (
        StatusCode::OK,
        Json(MeResponse {
            subject_id: "admin".into(),
            role: "admin".into(),
            csrf_token: csrf.clone(),
        }),
    )
        .into_response();
    issue_cookies(&mut response, &state, &session, &csrf, ADMIN_TTL);
    Ok(response)
}
pub(crate) async fn me(
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<MeResponse>, ApiError> {
    let csrf = cookie_value(&headers, CSRF_COOKIE).unwrap_or_default();
    Ok(Json(MeResponse {
        subject_id: session.subject_id,
        role: session.role,
        csrf_token: csrf,
    }))
}
pub(crate) async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
) -> Result<Response, ApiError> {
    verify_csrf(&headers, &session)?;
    state
        .store
        .revoke_auth_session(&session.id)
        .await
        .map_err(|e| {
            tracing::error!(?e, "session revocation failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось завершить сессию",
            )
        })?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    clear_cookies(&mut response, &state);
    Ok(response)
}
