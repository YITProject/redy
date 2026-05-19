use crate::authentication::extract_username_from_headers;
use crate::errors::ErrorResponse;
use crate::models::friend::*;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::Json;
use chrono::Utc;
use tracing::error;
use tracing::info;

use crate::AppState;

async fn send_system_notification(state: &AppState, to_username: &str, message: &str) {
    let clients_lock = state.clients.lock().await;
    if let Some(client_info) = clients_lock.get(to_username) {
        let client = client_info.lock().await;
        let system_message = serde_json::json!({
            "msg_type": "system",
            "content": message,
        });

        if let Err(e) = client.sender.send(system_message.to_string()).await {
            error!("发送系统消息给 {} 失败: {}", to_username, e);
        }
    }
}

pub async fn send_friend_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SendFriendRequestBody>,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let from_username = extract_username_from_headers(&headers)?;
    info!(
        "发送好友请求: {} -> {}",
        from_username, body.to_username
    );

    let connection = state
        .database
        .connect()
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    // 检查目标用户是否存在
    let mut user_rows = connection
        .query(
            "SELECT id FROM users WHERE username = ?",
            (body.to_username.clone(),),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    if user_rows
        .next()
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
        .is_none()
    {
        return Err(ErrorResponse::not_found("目标用户不存在"));
    }

    // 检查是否已经是好友
    let mut friend_rows = connection
        .query(
            "SELECT id FROM friends WHERE (user1 = ? AND user2 = ?) OR (user1 = ? AND user2 = ?)",
            (
                from_username.clone(),
                body.to_username.clone(),
                body.to_username.clone(),
                from_username.clone(),
            ),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    if friend_rows
        .next()
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
        .is_some()
    {
        return Err(ErrorResponse::bad_request("已经是好友了"));
    }

    // 检查是否已经发送过请求
    let mut request_rows = connection
        .query(
            "SELECT id, status FROM friend_requests WHERE from_username = ? AND to_username = ?",
            (from_username.clone(), body.to_username.clone()),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    if let Some(row) = request_rows
        .next()
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
    {
        let status: String = row
            .get(1)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

        if status == "pending" {
            return Err(ErrorResponse::bad_request("已经发送过好友请求"));
        }
    }

    // 插入好友请求
    connection
        .execute(
            "INSERT INTO friend_requests (from_username, to_username, status, created_at) VALUES (?, ?, 'pending', ?)",
            (
                from_username.clone(),
                body.to_username.clone(),
                Utc::now().to_rfc3339(),
            ),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    info!("好友请求发送成功: {} -> {}", from_username, body.to_username);

    send_system_notification(
        &state,
        &body.to_username,
        &format!("{} 向你发送了好友请求", from_username),
    )
    .await;

    Ok(())
}

pub async fn get_pending_friend_requests(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<FriendRequest>>, (StatusCode, Json<ErrorResponse>)> {
    let username = extract_username_from_headers(&headers)?;
    info!("获取用户 {} 的好友请求", username);

    let connection = state
        .database
        .connect()
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let mut rows = connection
        .query(
            "SELECT id, from_username, to_username, status, created_at FROM friend_requests WHERE to_username = ? AND status = 'pending'",
            (username.clone(),),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let mut requests = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
    {
        let id: i64 = row
            .get(0)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        let from_username: String = row
            .get(1)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        let to_username: String = row
            .get(2)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        let status: String = row
            .get(3)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        let created_at: String = row
            .get(4)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

        requests.push(FriendRequest {
            id,
            from_username,
            to_username,
            status,
            created_at,
        });
    }

    Ok(Json(requests))
}

pub async fn get_friend_list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<Friend>>, (StatusCode, Json<ErrorResponse>)> {
    let username = extract_username_from_headers(&headers)?;

    let connection = state
        .database
        .connect()
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let mut rows = connection
        .query(
            "SELECT id, user1, user2, created_at FROM friends WHERE user1 = ? OR user2 = ?",
            (username.clone(), username.clone()),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let mut friends = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
    {
        let id: i64 = row
            .get(0)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        let user1: String = row
            .get(1)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        let user2: String = row
            .get(2)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        let created_at: String = row
            .get(3)
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

        let friend_username = if user1 == username {
            user2
        } else {
            user1
        };
        friends.push(Friend {
            id,
            username: friend_username,
            created_at,
        });
    }

    Ok(Json(friends))
}

pub async fn respond_to_friend_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(request_id): Path<i64>,
    Json(body): Json<RespondFriendRequestBody>,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let username = extract_username_from_headers(&headers)?;

    let connection = state
        .database
        .connect()
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    // 获取好友请求信息
    let mut request_rows = connection
        .query(
            "SELECT from_username FROM friend_requests WHERE id = ? AND to_username = ? AND status = 'pending'",
            (request_id, username.clone()),
        )
        .await
        .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

    let from_username: String =
        if let Some(row) = request_rows
            .next()
            .await
            .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
        {
            row.get(0)
                .map_err(|e| ErrorResponse::internal_error(e.to_string()))?
        } else {
            return Err(ErrorResponse::not_found("好友请求不存在"));
        };

    match body.action.as_str() {
        "accept" => {
            // 添加好友关系
            connection
                .execute(
                    "INSERT INTO friends (user1, user2, created_at) VALUES (?, ?, ?)",
                    (
                        username.clone(),
                        from_username.clone(),
                        Utc::now().to_rfc3339(),
                    ),
                )
                .await
                .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

            // 更新请求状态
            connection
                .execute(
                    "UPDATE friend_requests SET status = 'accepted' WHERE id = ?",
                    (request_id,),
                )
                .await
                .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;

            // 通知双方
            send_system_notification(
                &state,
                &username,
                &format!("你和 {} 已经成为好友", from_username),
            )
            .await;
            send_system_notification(
                &state,
                &from_username,
                &format!("你和 {} 已经成为好友", username),
            )
            .await;
        }
        "reject" => {
            connection
                .execute(
                    "UPDATE friend_requests SET status = 'rejected' WHERE id = ?",
                    (request_id,),
                )
                .await
                .map_err(|e| ErrorResponse::internal_error(e.to_string()))?;
        }
        _ => {
            return Err(ErrorResponse::bad_request("无效的操作，请使用 accept 或 reject"));
        }
    }

    Ok(())
}
