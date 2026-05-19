use axum::http::StatusCode;
use axum::Json;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

pub type ApiError = (StatusCode, Json<ErrorResponse>);

impl ErrorResponse {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            error: message.into(),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> ApiError {
        (StatusCode::BAD_REQUEST, Json(Self::new(message)))
    }

    pub fn unauthorized(message: impl Into<String>) -> ApiError {
        (StatusCode::UNAUTHORIZED, Json(Self::new(message)))
    }

    pub fn not_found(message: impl Into<String>) -> ApiError {
        (StatusCode::NOT_FOUND, Json(Self::new(message)))
    }

    pub fn conflict(message: impl Into<String>) -> ApiError {
        (StatusCode::CONFLICT, Json(Self::new(message)))
    }

    pub fn internal_error(message: impl Into<String>) -> ApiError {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(Self::new(message)),
        )
    }
}
