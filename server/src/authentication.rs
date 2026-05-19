use crate::errors::ErrorResponse;
use axum::http::HeaderMap;
use axum::Json;
use jsonwebtoken::{decode, DecodingKey, Validation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    exp: usize,
}

pub fn verify_jwt(token: &str, secret: &str) -> Result<String, ()> {
    let validation = Validation::default();
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_ref()),
        &validation,
    )
    .map(|data| data.claims.sub)
    .map_err(|_| ())
}

pub fn extract_username_from_headers(
    headers: &HeaderMap,
) -> Result<String, (axum::http::StatusCode, Json<ErrorResponse>)> {
    headers
        .get("X-Username")
        .and_then(|h| h.to_str().ok())
        .map(|s| s.to_string())
        .ok_or_else(|| ErrorResponse::unauthorized("用户名未提供"))
}
