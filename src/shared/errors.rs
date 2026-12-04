use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

/// Transport-independent error data converted to the legacy-compatible API envelope.
#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    message: &'static str,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, message: &'static str) -> Self {
        Self { status, message }
    }
}

/// Build a consistent internal-error mapper for service and database operations.
pub(crate) fn internal<E: std::fmt::Debug>(
    context: &'static str,
    message: &'static str,
) -> impl Fn(E) -> ApiError {
    move |error| {
        tracing::error!(?error, context, "internal API failure");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

#[derive(Serialize)]
struct ApiErrorBody {
    message: &'static str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ApiErrorBody {
                message: self.message,
            }),
        )
            .into_response()
    }
}
