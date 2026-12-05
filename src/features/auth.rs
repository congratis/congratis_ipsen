use crate::shared::crypto::{digest, random_secret};
use crate::{shared::errors::internal, ApiError, AppState};
use argon2::{
    password_hash::{PasswordHash, PasswordVerifier},
    Argon2,
};
use axum::{
    extract::{ConnectInfo, Extension, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use christmas_greetings::postgres::store::{AuthSession, NewAdminSession, NewParticipantSession};
use congratis_api_types::auth::{MeResponse, Role};
use congratis_domain::is_valid_secret as domain_is_valid_secret;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

const SESSION_COOKIE: &str = "congratis_session";
const CSRF_COOKIE: &str = "congratis_csrf";
const PARTICIPANT_TTL: i64 = 60 * 60 * 24 * 30;
const ADMIN_TTL: i64 = 60 * 60 * 8;
const ADMIN_LOGIN_LIMIT: usize = 5;
const ADMIN_LOGIN_WINDOW: Duration = Duration::from_secs(60);

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = Sha256::digest(left.as_bytes());
    let right = Sha256::digest(right.as_bytes());
    bool::from(left[..].ct_eq(&right[..]))
}

fn record_login_attempt(attempts: &mut VecDeque<Instant>, now: Instant) -> Option<u64> {
    while attempts
        .front()
        .is_some_and(|oldest| now.duration_since(*oldest) >= ADMIN_LOGIN_WINDOW)
    {
        attempts.pop_front();
    }

    if attempts.len() >= ADMIN_LOGIN_LIMIT {
        return attempts.front().map(|oldest| {
            ADMIN_LOGIN_WINDOW
                .saturating_sub(now.duration_since(*oldest))
                .as_secs()
                .max(1)
        });
    }

    attempts.push_back(now);
    None
}

pub(crate) async fn rate_limit_admin_login(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let proxy_ip = state
        .config
        .trust_proxy
        .then(|| {
            request
                .headers()
                .get("x-real-ip")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<IpAddr>().ok())
        })
        .flatten();
    let peer_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(address)| address.ip());
    let client_ip = proxy_ip
        .or(peer_ip)
        .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    let now = Instant::now();
    let mut attempts_by_ip = state.admin_login_attempts.lock().await;
    attempts_by_ip.retain(|_, attempts| {
        while attempts
            .front()
            .is_some_and(|oldest| now.duration_since(*oldest) >= ADMIN_LOGIN_WINDOW)
        {
            attempts.pop_front();
        }
        !attempts.is_empty()
    });
    let attempts = attempts_by_ip.entry(client_ip).or_default();
    if let Some(retry_after) = record_login_attempt(attempts, now) {
        let mut response = ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "Слишком много попыток входа. Повторите позже.",
        )
        .into_response();
        if let Ok(value) = HeaderValue::from_str(&retry_after.to_string()) {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        return response;
    }
    drop(attempts_by_ip);
    next.run(request).await
}

#[derive(Deserialize)]
pub(crate) struct ParticipantExchange {
    token: String,
}
#[derive(Deserialize)]
pub(crate) struct AdminLogin {
    username: String,
    password: String,
}
pub(crate) fn is_valid_secret(value: &str) -> bool {
    domain_is_valid_secret(value)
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
    if state.config.cookie_secure {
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
        .get_app_auth_session(&digest(&raw))
        .await
        .map_err(internal("session lookup failed", "Ошибка проверки сессии"))?
        .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Сессия не найдена"))?;
    if session.revoked {
        return Err(ApiError::with_code(
            StatusCode::UNAUTHORIZED,
            "SESSION_REVOKED",
            "Сессия отозвана. Вы вошли с другого устройства. Откройте свою ссылку ещё раз.",
        ));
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
    let cookie_matches = constant_time_eq(&cookie, supplied);
    let session_matches = constant_time_eq(&digest(supplied), &session.csrf_hash);
    if !(cookie_matches & session_matches) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Некорректный CSRF token",
        ));
    }
    Ok(())
}
async fn new_admin_session(
    state: &AppState,
    admin_subject: String,
    ttl: i64,
) -> Result<(String, String), ApiError> {
    let raw_session = random_secret();
    let raw_csrf = random_secret();
    let now = chrono::Utc::now();
    let session = NewAdminSession {
        id: digest(&raw_session),
        admin_subject,
        csrf_hash: digest(&raw_csrf),
        created_at: now,
        expires_at: now + chrono::Duration::seconds(ttl),
    };
    state
        .store
        .create_admin_session(&session)
        .await
        .map_err(|error| {
            tracing::error!(?error, "administrator session creation failed");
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
    let raw_session = random_secret();
    let raw_csrf = random_secret();
    let now = chrono::Utc::now();
    let session = NewParticipantSession {
        id: digest(&raw_session),
        csrf_hash: digest(&raw_csrf),
        created_at: now,
        expires_at: now + chrono::Duration::seconds(PARTICIPANT_TTL),
    };
    let ornament = state
        .store
        .exchange_invitation(&digest(token), &session)
        .await
        .map_err(|error| {
            tracing::error!(?error, "atomic invitation exchange failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Ошибка активации приглашения",
            )
        })?
        .ok_or(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение отозвано или недействительно",
        ))?;
    let mut response = (
        StatusCode::OK,
        Json(MeResponse {
            subject_id: ornament.to_string(),
            role: Role::Participant,
            csrf_token: raw_csrf.clone(),
        }),
    )
        .into_response();
    issue_cookies(
        &mut response,
        &state,
        &raw_session,
        &raw_csrf,
        PARTICIPANT_TTL,
    );
    Ok(response)
}
pub(crate) async fn admin_login(
    State(state): State<AppState>,
    Json(payload): Json<AdminLogin>,
) -> Result<Response, ApiError> {
    let username_matches = constant_time_eq(&payload.username, &state.config.admin_username);
    let parsed = PasswordHash::new(&state.config.admin_password_hash).map_err(|_| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Некорректная конфигурация пароля администратора",
        )
    })?;
    let password_matches = Argon2::default()
        .verify_password(payload.password.as_bytes(), &parsed)
        .is_ok();
    if !(username_matches & password_matches) {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Неверный логин или пароль",
        ));
    }
    let (session, csrf) =
        new_admin_session(&state, state.config.admin_username.clone(), ADMIN_TTL).await?;
    let mut response = (
        StatusCode::OK,
        Json(MeResponse {
            subject_id: "admin".into(),
            role: Role::Admin,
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
        subject_id: session.principal.subject_id(),
        role: if session.principal.is_admin() {
            Role::Admin
        } else {
            Role::Participant
        },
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
        .map_err(internal(
            "session revocation failed",
            "Не удалось завершить сессию",
        ))?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    clear_cookies(&mut response, &state);
    Ok(response)
}

#[cfg(test)]
mod security_tests {
    use super::{constant_time_eq, record_login_attempt};
    use std::{
        collections::VecDeque,
        time::{Duration, Instant},
    };

    #[test]
    fn secret_comparison_checks_equal_and_unequal_values() {
        assert!(constant_time_eq("same-secret", "same-secret"));
        assert!(!constant_time_eq("same-secret", "other-secret"));
        assert!(!constant_time_eq("short", "a-much-longer-value"));
    }

    #[test]
    fn admin_login_limit_allows_five_attempts_per_minute() {
        let start = Instant::now();
        let mut attempts = VecDeque::new();

        for offset in 0..5 {
            assert_eq!(
                record_login_attempt(&mut attempts, start + Duration::from_secs(offset)),
                None
            );
        }

        assert_eq!(
            record_login_attempt(&mut attempts, start + Duration::from_secs(5)),
            Some(55)
        );
        assert_eq!(
            record_login_attempt(&mut attempts, start + Duration::from_secs(60)),
            None
        );
    }
}
