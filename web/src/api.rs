//! HTTP-клиент: запросы, разбор ошибок, JSON-хелперы.

use crate::prelude::*;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApiError {
    Network,
    /// The server stayed silent past `util::REQUEST_TIMEOUT_MS`; like `Network`, the
    /// request may still have reached it.
    Timeout,
    Unauthorized,
    UnauthorizedMessage(String),
    SessionReplaced,
    Forbidden,
    NotFound,
    Conflict,
    TooLarge,
    RateLimited,
    Server,
    BadResponse,
    Message(String),
}

impl ApiError {
    /// Whether a failed auth mutation may have reached the server and changed its cookie.
    pub(crate) fn is_ambiguous(&self) -> bool {
        match self {
            Self::Network | Self::Timeout | Self::BadResponse | Self::Server => true,
            Self::Unauthorized
            | Self::UnauthorizedMessage(_)
            | Self::SessionReplaced
            | Self::Forbidden
            | Self::NotFound
            | Self::Conflict
            | Self::TooLarge
            | Self::RateLimited
            | Self::Message(_) => false,
        }
    }

    /// Whether the server has said this session no longer exists (expired, revoked or
    /// replaced). The one definition shared by every path that ends a session.
    pub(crate) fn ends_session(&self) -> bool {
        matches!(
            self,
            Self::Unauthorized | Self::UnauthorizedMessage(_) | Self::SessionReplaced
        )
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Network => {
                "Не удалось связаться с сервером. Проверьте подключение и повторите попытку."
            }
            Self::Timeout => {
                "Сервер не ответил вовремя. Проверьте подключение и повторите попытку."
            }
            Self::Unauthorized => "Сессия истекла. Войдите снова.",
            Self::UnauthorizedMessage(message) => message,
            Self::SessionReplaced => "Вы вошли с другого устройства. Откройте свою ссылку ещё раз.",
            Self::Forbidden => "Недостаточно прав для выполнения действия.",
            Self::NotFound => "Запрашиваемые данные не найдены.",
            Self::Conflict => "Данные уже изменились. Обновите страницу и повторите попытку.",
            Self::TooLarge => "Размер отправленных данных превышает допустимый.",
            Self::RateLimited => "Слишком много запросов. Попробуйте позже.",
            Self::Server => "Сервер временно недоступен. Попробуйте позже.",
            Self::BadResponse => "Сервер вернул некорректный ответ. Повторите попытку.",
            Self::Message(message) => message,
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for ApiError {}

async fn api_request<F, E>(
    request: F,
    allow_unauthorized: bool,
) -> Result<gloo_net::http::Response, ApiError>
where
    F: Future<Output = Result<gloo_net::http::Response, E>>,
{
    let response = request.await.map_err(|_| ApiError::Network)?;

    if response.ok() || (allow_unauthorized && response.status() == 401) {
        Ok(response)
    } else {
        Err(response_error(response).await)
    }
}

async fn response_error(response: gloo_net::http::Response) -> ApiError {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    error_from_parts(status, &body)
}

/// Чистая часть разбора ошибки: статус и тело ответа → `ApiError`.
fn error_from_parts(status: u16, body: &str) -> ApiError {
    let value = serde_json::from_str::<serde_json::Value>(body).ok();
    if status == 401 {
        if value
            .as_ref()
            .and_then(|value| value.get("code"))
            .and_then(serde_json::Value::as_str)
            == Some("SESSION_REVOKED")
        {
            return ApiError::SessionReplaced;
        }
        // Keep the server's 401 message for login and recovery UI while still
        // preserving its authentication-failure classification.
        return value
            .as_ref()
            .and_then(|value| value.get("message"))
            .and_then(serde_json::Value::as_str)
            .filter(|message| !message.trim().is_empty())
            .map(|message| ApiError::UnauthorizedMessage(message.to_owned()))
            .unwrap_or(ApiError::Unauthorized);
    }
    if let Some(value) = value {
        if let Some(message) = value.get("message").and_then(serde_json::Value::as_str) {
            if !message.trim().is_empty() {
                return ApiError::Message(message.to_owned());
            }
        }
    }

    match status {
        401 => ApiError::Unauthorized,
        403 => ApiError::Forbidden,
        404 => ApiError::NotFound,
        409 => ApiError::Conflict,
        413 => ApiError::TooLarge,
        429 => ApiError::RateLimited,
        500..=599 => ApiError::Server,
        _ => ApiError::Message(format!("Не удалось выполнить запрос (HTTP {status}).")),
    }
}

async fn parse_json<T: for<'de> Deserialize<'de>>(
    response: gloo_net::http::Response,
) -> Result<T, ApiError> {
    response
        .json::<T>()
        .await
        .map_err(|_| ApiError::BadResponse)
}

pub(crate) async fn fetch_me() -> Result<Option<User>, ApiError> {
    let response = api_request(Request::get("/api/me").send(), true).await?;
    if response.status() == 401 {
        let error = response_error(response).await;
        return match error {
            ApiError::SessionReplaced => Err(ApiError::SessionReplaced),
            _ => Ok(None),
        };
    }
    parse_json::<User>(response).await.map(Some)
}

pub(crate) async fn get_json<T: for<'de> Deserialize<'de>>(path: &str) -> Result<T, ApiError> {
    let response = api_request(Request::get(path).send(), false).await?;
    parse_json(response).await
}

pub(crate) async fn post_json<T: for<'de> Deserialize<'de>>(
    path: &str,
    body: &impl Serialize,
    csrf: Option<&str>,
) -> Result<T, ApiError> {
    let mut request = Request::post(path).header("content-type", "application/json");
    if let Some(token) = csrf {
        request = request.header("x-csrf-token", token);
    }
    let request = request.json(body).map_err(|_| ApiError::BadResponse)?;
    let response = api_request(request.send(), false).await?;
    parse_json(response).await
}

pub(crate) async fn post_empty(path: &str, csrf: &str) -> Result<(), ApiError> {
    api_request(
        Request::post(path).header("x-csrf-token", csrf).send(),
        false,
    )
    .await?;
    Ok(())
}

pub(crate) async fn delete_json(
    path: &str,
    body: &impl Serialize,
    csrf: &str,
) -> Result<(), ApiError> {
    let request = Request::delete(path)
        .header("content-type", "application/json")
        .header("x-csrf-token", csrf)
        .json(body)
        .map_err(|_| ApiError::BadResponse)?;
    api_request(request.send(), false).await?;
    Ok(())
}

/// Типизированные операции админского API.
pub(crate) mod admin {
    use super::{delete_json, error_from_parts, post_empty, post_json, ApiError};
    use crate::models::{CreateCampaignResponse, CreatedInvitation};
    use congratis_api_types::campaigns::{
        AdvanceCampaignPhaseRequest, AdvanceCampaignPhaseResponse, CampaignPhase,
    };
    use serde::Deserialize;

    /// Результат неудачного перехода фазы: коды конфликтов сервера разобраны в варианты.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum AdvanceError {
        /// `PHASE_MISMATCH`: фазу уже изменил другой администратор или вкладка.
        PhaseMismatch,
        /// `ALREADY_FINAL`: кампания уже в презентации.
        AlreadyFinal,
        /// `NOT_ENOUGH_GREETINGS`: сервер вернул актуальное число отправленных поздравлений.
        NotEnoughGreetings { required: usize, actual: usize },
        /// Всё остальное: сеть, права, неактивная кампания, 5xx.
        Other(ApiError),
    }

    #[derive(Deserialize)]
    struct AdvanceErrorBody {
        code: Option<String>,
        details: Option<AdvanceErrorDetails>,
    }

    #[derive(Deserialize)]
    struct AdvanceErrorDetails {
        required: usize,
        actual: usize,
    }

    pub(crate) fn classify_advance_error(status: u16, body: &str) -> AdvanceError {
        let parsed = serde_json::from_str::<AdvanceErrorBody>(body).ok();
        match parsed {
            Some(AdvanceErrorBody {
                code: Some(code),
                details,
            }) => match code.as_str() {
                "PHASE_MISMATCH" => AdvanceError::PhaseMismatch,
                "ALREADY_FINAL" => AdvanceError::AlreadyFinal,
                "NOT_ENOUGH_GREETINGS" => match details {
                    Some(details) => AdvanceError::NotEnoughGreetings {
                        required: details.required,
                        actual: details.actual,
                    },
                    None => AdvanceError::Other(error_from_parts(status, body)),
                },
                _ => AdvanceError::Other(error_from_parts(status, body)),
            },
            _ => AdvanceError::Other(error_from_parts(status, body)),
        }
    }

    /// Транзакционный переход фазы. `expected` защищает от конкурентных изменений.
    pub(crate) async fn advance_phase(
        campaign_id: &str,
        expected: CampaignPhase,
        csrf: &str,
    ) -> Result<AdvanceCampaignPhaseResponse, AdvanceError> {
        let path = format!("/api/admin/campaigns/{campaign_id}/phase/advance");
        let body = AdvanceCampaignPhaseRequest {
            expected_phase: expected.as_str().to_owned(),
        };
        let request = gloo_net::http::Request::post(&path)
            .header("content-type", "application/json")
            .header("x-csrf-token", csrf)
            .json(&body)
            .map_err(|_| AdvanceError::Other(ApiError::BadResponse))?;
        let response = request
            .send()
            .await
            .map_err(|_| AdvanceError::Other(ApiError::Network))?;
        if response.ok() {
            return response
                .json::<AdvanceCampaignPhaseResponse>()
                .await
                .map_err(|_| AdvanceError::Other(ApiError::BadResponse));
        }
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        Err(classify_advance_error(status, &text))
    }

    #[derive(Debug, Deserialize)]
    pub(crate) struct ReissuedInvitation {
        pub(crate) token: String,
    }

    pub(crate) async fn create_campaign(
        name: &str,
        participant_count: i16,
        csrf: &str,
    ) -> Result<CreateCampaignResponse, ApiError> {
        let body = serde_json::json!({
            "name": name,
            "participant_count": participant_count,
        });
        post_json("/api/admin/campaigns", &body, Some(csrf)).await
    }

    pub(crate) async fn delete_campaign(
        campaign_id: &str,
        confirm_name: &str,
        csrf: &str,
    ) -> Result<(), ApiError> {
        let path = format!("/api/admin/campaigns/{campaign_id}");
        let body = serde_json::json!({ "confirm_name": confirm_name });
        delete_json(&path, &body, csrf).await
    }

    pub(crate) async fn add_invitations(
        campaign_id: &str,
        count: i16,
        csrf: &str,
    ) -> Result<Vec<CreatedInvitation>, ApiError> {
        let path = format!("/api/admin/campaigns/{campaign_id}/invitations");
        let body = serde_json::json!({ "count": count });
        post_json(&path, &body, Some(csrf)).await
    }

    pub(crate) async fn campaign_links(
        campaign_id: &str,
    ) -> Result<crate::models::CampaignLinks, ApiError> {
        let path = format!("/api/admin/campaigns/{campaign_id}/links");
        super::get_json(&path).await
    }

    pub(crate) async fn reissue(
        campaign_id: &str,
        ornament_number: i16,
        csrf: &str,
    ) -> Result<ReissuedInvitation, ApiError> {
        let path =
            format!("/api/admin/campaigns/{campaign_id}/invitations/{ornament_number}/reissue");
        post_json(&path, &serde_json::json!({}), Some(csrf)).await
    }

    pub(crate) async fn revoke(
        campaign_id: &str,
        ornament_number: i16,
        csrf: &str,
    ) -> Result<(), ApiError> {
        let path =
            format!("/api/admin/campaigns/{campaign_id}/invitations/{ornament_number}/revoke");
        post_empty(&path, csrf).await
    }
}

#[cfg(test)]
mod advance_error_tests {
    use super::admin::{classify_advance_error, AdvanceError};
    use super::ApiError;

    #[test]
    fn maps_phase_mismatch_and_final() {
        let body = r#"{"code":"PHASE_MISMATCH","message":"x"}"#;
        assert_eq!(
            classify_advance_error(409, body),
            AdvanceError::PhaseMismatch
        );
        let body = r#"{"code":"ALREADY_FINAL","message":"x"}"#;
        assert_eq!(
            classify_advance_error(409, body),
            AdvanceError::AlreadyFinal
        );
    }

    #[test]
    fn maps_not_enough_greetings_with_actual_count() {
        let body =
            r#"{"code":"NOT_ENOUGH_GREETINGS","message":"x","details":{"required":3,"actual":2}}"#;
        assert_eq!(
            classify_advance_error(409, body),
            AdvanceError::NotEnoughGreetings {
                required: 3,
                actual: 2
            }
        );
    }

    #[test]
    fn not_enough_without_details_falls_back_to_message() {
        let body = r#"{"code":"NOT_ENOUGH_GREETINGS","message":"Мало"}"#;
        assert_eq!(
            classify_advance_error(409, body),
            AdvanceError::Other(ApiError::Message("Мало".into()))
        );
    }

    #[test]
    fn revoked_session_is_classified_by_stable_code_not_message_text() {
        use super::error_from_parts;

        assert_eq!(
            error_from_parts(
                401,
                r#"{"code":"SESSION_REVOKED","message":"Текст сообщения изменился"}"#
            ),
            ApiError::SessionReplaced
        );
        assert_eq!(
            error_from_parts(401, r#"{"message":"Срок действия сессии истёк"}"#),
            ApiError::UnauthorizedMessage("Срок действия сессии истёк".into())
        );
    }

    #[test]
    fn other_errors_keep_server_message_or_status() {
        let body =
            r#"{"code":"CAMPAIGN_INACTIVE","message":"Нельзя изменить фазу неактивной кампании."}"#;
        assert_eq!(
            classify_advance_error(409, body),
            AdvanceError::Other(ApiError::Message(
                "Нельзя изменить фазу неактивной кампании.".into()
            ))
        );
        assert_eq!(
            classify_advance_error(502, "<html>"),
            AdvanceError::Other(ApiError::Server)
        );
    }
}
