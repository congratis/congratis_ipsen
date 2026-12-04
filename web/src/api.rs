//! HTTP-клиент: запросы, разбор ошибок, JSON-хелперы.

use crate::prelude::*;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApiError {
    Network,
    Unauthorized,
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

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Network => {
                "Не удалось связаться с сервером. Проверьте подключение и повторите попытку."
            }
            Self::Unauthorized => "Сессия истекла. Войдите снова.",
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

    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) {
        if let Some(message) = value.get("message").and_then(serde_json::Value::as_str) {
            if !message.trim().is_empty() {
                if status == 401 && message.starts_with("Сессия отозвана.") {
                    return ApiError::SessionReplaced;
                }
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
    use super::{delete_json, post_empty, post_json, ApiError};
    use crate::models::{CreateCampaignResponse, CreatedInvitation};
    use serde::Deserialize;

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
