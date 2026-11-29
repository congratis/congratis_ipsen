//! HTTP-клиент: запросы, разбор ошибок, JSON-хелперы.

use crate::prelude::*;

async fn api_request<F, E>(
    request: F,
    allow_unauthorized: bool,
) -> Result<gloo_net::http::Response, String>
where
    F: Future<Output = Result<gloo_net::http::Response, E>>,
{
    let response = request.await.map_err(|_| {
        "Не удалось связаться с сервером. Проверьте подключение и повторите попытку.".to_owned()
    })?;

    if response.ok() || (allow_unauthorized && response.status() == 401) {
        Ok(response)
    } else {
        Err(response_error(response).await)
    }
}

async fn response_error(response: gloo_net::http::Response) -> String {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();

    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) {
        if let Some(message) = value.get("message").and_then(serde_json::Value::as_str) {
            if !message.trim().is_empty() {
                return message.to_owned();
            }
        }
    }

    match status {
        401 => "Сессия истекла. Войдите снова.".to_owned(),
        403 => "Недостаточно прав для выполнения действия.".to_owned(),
        404 => "Запрашиваемые данные не найдены.".to_owned(),
        409 => "Данные уже изменились. Обновите страницу и повторите попытку.".to_owned(),
        413 => "Размер отправленных данных превышает допустимый.".to_owned(),
        429 => "Слишком много запросов. Попробуйте позже.".to_owned(),
        500..=599 => "Сервер временно недоступен. Попробуйте позже.".to_owned(),
        _ => format!("Не удалось выполнить запрос (HTTP {status})."),
    }
}

async fn parse_json<T: for<'de> Deserialize<'de>>(
    response: gloo_net::http::Response,
) -> Result<T, String> {
    response
        .json::<T>()
        .await
        .map_err(|_| "Сервер вернул некорректный ответ. Повторите попытку.".to_owned())
}

pub(crate) async fn fetch_me() -> Result<Option<User>, String> {
    let response = api_request(Request::get("/api/me").send(), true).await?;
    if response.status() == 401 {
        return Ok(None);
    }
    parse_json::<User>(response).await.map(Some)
}

pub(crate) async fn get_json<T: for<'de> Deserialize<'de>>(path: &str) -> Result<T, String> {
    let response = api_request(Request::get(path).send(), false).await?;
    parse_json(response).await
}

pub(crate) async fn post_json<T: for<'de> Deserialize<'de>>(
    path: &str,
    body: &impl Serialize,
    csrf: Option<&str>,
) -> Result<T, String> {
    let mut request = Request::post(path).header("content-type", "application/json");
    if let Some(token) = csrf {
        request = request.header("x-csrf-token", token);
    }
    let request = request
        .json(body)
        .map_err(|_| "Не удалось подготовить запрос. Повторите попытку.".to_owned())?;
    let response = api_request(request.send(), false).await?;
    parse_json(response).await
}

pub(crate) async fn post_empty(path: &str, csrf: &str) -> Result<(), String> {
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
) -> Result<(), String> {
    let request = Request::delete(path)
        .header("content-type", "application/json")
        .header("x-csrf-token", csrf)
        .json(body)
        .map_err(|_| "Не удалось подготовить запрос. Повторите попытку.".to_owned())?;
    api_request(request.send(), false).await?;
    Ok(())
}

