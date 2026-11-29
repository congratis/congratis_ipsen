use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

/// Stable classification for API failures. The HTTP status is derived at the boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApiErrorKind {
    BadRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    ServiceUnavailable,
    InternalServerError,
    Other(StatusCode),
}

impl ApiErrorKind {
    pub(crate) fn from_status(status: StatusCode) -> Self {
        match status {
            StatusCode::BAD_REQUEST => Self::BadRequest,
            StatusCode::UNAUTHORIZED => Self::Unauthorized,
            StatusCode::FORBIDDEN => Self::Forbidden,
            StatusCode::NOT_FOUND => Self::NotFound,
            StatusCode::CONFLICT => Self::Conflict,
            StatusCode::SERVICE_UNAVAILABLE => Self::ServiceUnavailable,
            StatusCode::INTERNAL_SERVER_ERROR => Self::InternalServerError,
            other => Self::Other(other),
        }
    }

    pub(crate) fn status(self) -> StatusCode {
        match self {
            Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::InternalServerError => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Other(status) => status,
        }
    }
}

/// Transport-independent error data converted to the legacy-compatible API envelope.
#[derive(Debug)]
pub(crate) struct ApiError {
    kind: ApiErrorKind,
    message: &'static str,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, message: &'static str) -> Self {
        Self {
            kind: ApiErrorKind::from_status(status),
            message,
        }
    }
}

#[derive(Serialize)]
struct ApiErrorBody {
    message: &'static str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.kind.status(),
            Json(ApiErrorBody {
                message: self.message,
            }),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::ApiErrorKind;
    use axum::http::StatusCode;

    #[test]
    fn known_error_kinds_round_trip_http_status_codes() {
        let cases = [
            (StatusCode::BAD_REQUEST, ApiErrorKind::BadRequest),
            (StatusCode::UNAUTHORIZED, ApiErrorKind::Unauthorized),
            (StatusCode::FORBIDDEN, ApiErrorKind::Forbidden),
            (StatusCode::NOT_FOUND, ApiErrorKind::NotFound),
            (StatusCode::CONFLICT, ApiErrorKind::Conflict),
            (
                StatusCode::SERVICE_UNAVAILABLE,
                ApiErrorKind::ServiceUnavailable,
            ),
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ApiErrorKind::InternalServerError,
            ),
        ];

        for (status, expected) in cases {
            let kind = ApiErrorKind::from_status(status);
            assert_eq!(kind, expected);
            assert_eq!(kind.status(), status);
        }
    }

    #[test]
    fn unknown_status_codes_are_preserved() {
        let status = StatusCode::TOO_MANY_REQUESTS;
        let kind = ApiErrorKind::from_status(status);
        assert_eq!(kind, ApiErrorKind::Other(status));
        assert_eq!(kind.status(), status);
    }
}
