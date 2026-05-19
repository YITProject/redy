use crate::config;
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

pub fn verify_jwt(token: &str) -> Result<String, ()> {
    let validation = Validation::default();
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(config::JWT_SECRET.as_ref()),
        &validation,
    )
    .map(|data| data.claims.sub)
    .map_err(|_| ())
}

pub fn extract_username_from_headers(
    headers: &HeaderMap,
) -> Result<String, (axum::http::StatusCode, Json<ErrorResponse>)> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .ok_or_else(|| ErrorResponse::unauthorized("未提供认证令牌"))?;

    verify_jwt(token).map_err(|_| ErrorResponse::unauthorized("认证令牌无效"))
}
