use crate::config;
use crate::errors::ErrorResponse;
use crate::models::authentication::*;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use bcrypt::{hash, verify};
use chrono::{Duration, Utc};
use jsonwebtoken::{encode, EncodingKey, Header};
use tracing::info;

use crate::AppState;

pub async fn register(
    State(state): State<AppState>,
    Json(request): Json<RegisterRequest>,
) -> Result<Json<AuthenticationResponse>, (StatusCode, Json<ErrorResponse>)> {
    let connection = state
        .database
        .connect()
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let password_hash =
        hash(request.password.as_bytes(), bcrypt::DEFAULT_COST)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let result = connection
        .execute(
            "INSERT INTO users (username, password_hash) VALUES (?, ?)",
            (request.username.clone(), password_hash),
        )
        .await;

    match result {
        Ok(_) => {
            let claims = Claims {
                sub: request.username.clone(),
                exp: (Utc::now() + Duration::hours(config::JWT_EXPIRY_HOURS)).timestamp() as usize,
            };

            let token = encode(
                &Header::default(),
                &claims,
                &EncodingKey::from_secret(config::JWT_SECRET.as_ref()),
            )
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

            info!("用户 {} 注册成功", request.username);

            Ok(Json(AuthenticationResponse {
                token,
                username: request.username,
            }))
        }
        Err(e) if e.to_string().contains("UNIQUE constraint failed") => {
            Err(ErrorResponse::conflict("用户名已存在"))
        }
        Err(e) => Err(ErrorResponse::internal_error(e.to_string())),
    }
}

pub async fn login(
    State(state): State<AppState>,
    Json(request): Json<LoginRequest>,
) -> Result<Json<AuthenticationResponse>, (StatusCode, Json<ErrorResponse>)> {
    let connection = state
        .database
        .connect()
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let mut rows = connection
        .query(
            "SELECT password_hash FROM users WHERE username = ?",
            (request.username.clone(),),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let row_result = rows
        .next()
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    if let Some(row) = row_result {
        let password_hash: String = row
            .get(0)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

        if verify(request.password.as_bytes(), &password_hash)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
        {
            let claims = Claims {
                sub: request.username.clone(),
                exp: (Utc::now() + Duration::hours(config::JWT_EXPIRY_HOURS)).timestamp() as usize,
            };

            let token = encode(
                &Header::default(),
                &claims,
                &EncodingKey::from_secret(config::JWT_SECRET.as_ref()),
            )
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

            info!("用户 {} 登录成功", request.username);

            return Ok(Json(AuthenticationResponse {
                token,
                username: request.username,
            }));
        }
    }

    Err(ErrorResponse::unauthorized("用户名或密码错误"))
}
