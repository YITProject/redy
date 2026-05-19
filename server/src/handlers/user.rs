use crate::authentication::extract_username_from_headers;
use crate::errors::ErrorResponse;
use crate::models::friend::SearchUserQuery;
use crate::models::friend::UserSearchResponse;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::Json;

use crate::AppState;

pub async fn search_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SearchUserQuery>,
) -> Result<Json<UserSearchResponse>, (StatusCode, Json<ErrorResponse>)> {
    let _username = extract_username_from_headers(&headers)?;

    let connection = state
        .database
        .connect()
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let mut rows = connection
        .query(
            "SELECT username FROM users WHERE username LIKE ? ORDER BY username",
            (format!("%{}%", query.keyword),),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    if let Some(row) = rows
        .next()
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
    {
        let username: String = row
            .get(0)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        Ok(Json(UserSearchResponse { username }))
    } else {
        Err(ErrorResponse::not_found("用户不存在"))
    }
}
