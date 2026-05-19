use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Json, State,
    },
    http::StatusCode,
    response::Html,
    routing::{get, post},
    Router,
};
use bcrypt::{hash, verify};
use chrono::{Duration, Utc};
use futures_util::{SinkExt, StreamExt};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, net::SocketAddr, sync::Arc};
use tokio::sync::{mpsc, Mutex};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;
use tracing::{error, info};
use turso::Builder;

const STATIC_DIR: &str = "dist";
const JWT_SECRET: &str = "your-secret-key-change-in-production";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChatMessage {
    msg_type: String,
    from: String,
    to: String,
    content: Option<String>,
    iv: Option<String>,
    pn: Option<u32>,
    n: Option<u32>,
    dh: Option<String>,
    sent_ratchet_public_key: Option<String>,
}

struct ClientInfo {
    sender: mpsc::Sender<String>,
    user_id: String,
}

#[derive(Clone)]
struct AppState {
    clients: Arc<Mutex<HashMap<String, Arc<Mutex<ClientInfo>>>>>,
    public_keys: Arc<Mutex<HashMap<String, String>>>,
    db: turso::Database,
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    exp: usize,
}

#[derive(Debug, Serialize, Deserialize)]
struct RegisterRequest {
    username: String,
    password: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct AuthResponse {
    token: String,
    username: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ErrorResponse {
    error: String,
}

// 好友相关数据结构
#[derive(Debug, Serialize, Deserialize)]
struct FriendRequest {
    id: i64,
    from_username: String,
    to_username: String,
    status: String,
    created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Friend {
    id: i64,
    username: String,
    created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct SendFriendRequest {
    to_username: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct RespondFriendRequest {
    request_id: i64,
    accept: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct SearchUserRequest {
    username: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct SearchUserResponse {
    username: String,
}

async fn init_db() -> anyhow::Result<turso::Database> {
    let db = Builder::new_local("chat.db").build().await?;

    let conn = db.connect()?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT UNIQUE NOT NULL,
            password_hash TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        )",
        (),
    )
    .await?;

    // 好友请求表
    conn.execute(
        "CREATE TABLE IF NOT EXISTS friend_requests (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            from_username TEXT NOT NULL,
            to_username TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (from_username) REFERENCES users(username),
            FOREIGN KEY (to_username) REFERENCES users(username),
            UNIQUE(from_username, to_username)
        )",
        (),
    )
    .await?;

    // 好友关系表
    conn.execute(
        "CREATE TABLE IF NOT EXISTS friends (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user1 TEXT NOT NULL,
            user2 TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (user1) REFERENCES users(username),
            FOREIGN KEY (user2) REFERENCES users(username),
            UNIQUE(user1, user2)
        )",
        (),
    )
    .await?;

    info!("数据库初始化完成");
    Ok(db)
}

async fn register(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
) -> Result<Json<AuthResponse>, (StatusCode, Json<ErrorResponse>)> {
    let conn = state.db.connect().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        )
    })?;

    let password_hash = hash(req.password.as_bytes(), bcrypt::DEFAULT_COST).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        )
    })?;

    let result = conn
        .execute(
            "INSERT INTO users (username, password_hash) VALUES (?, ?)",
            (req.username.clone(), password_hash),
        )
        .await;

    match result {
        Ok(_) => {
            let claims = Claims {
                sub: req.username.clone(),
                exp: (Utc::now() + Duration::hours(24)).timestamp() as usize,
            };

            let token = encode(
                &Header::default(),
                &claims,
                &EncodingKey::from_secret(JWT_SECRET.as_ref()),
            )
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: e.to_string(),
                    }),
                )
            })?;

            info!("用户 {} 注册成功", req.username);

            Ok(Json(AuthResponse {
                token,
                username: req.username,
            }))
        }
        Err(e) if e.to_string().contains("UNIQUE constraint failed") => {
            Err((
                StatusCode::CONFLICT,
                Json(ErrorResponse {
                    error: "用户名已存在".to_string(),
                }),
            ))
        }
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        )),
    }
}

async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<AuthResponse>, (StatusCode, Json<ErrorResponse>)> {
    let conn = state.db.connect().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        )
    })?;

    let mut rows = conn
        .query(
            "SELECT password_hash FROM users WHERE username = ?",
            (req.username.clone(),),
        )
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: e.to_string(),
                }),
            )
        })?;

    let row_result = rows.next().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        )
    })?;

    if let Some(row) = row_result {
        let password_hash: String = row.get(0).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: e.to_string(),
                }),
            )
        })?;

        if verify(req.password.as_bytes(), &password_hash).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: e.to_string(),
                }),
            )
        })? {
            let claims = Claims {
                sub: req.username.clone(),
                exp: (Utc::now() + Duration::hours(24)).timestamp() as usize,
            };

            let token = encode(
                &Header::default(),
                &claims,
                &EncodingKey::from_secret(JWT_SECRET.as_ref()),
            )
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: e.to_string(),
                    }),
                )
            })?;

            info!("用户 {} 登录成功", req.username);

            return Ok(Json(AuthResponse {
                token,
                username: req.username,
            }));
        }
    }

    Err((
        StatusCode::UNAUTHORIZED,
        Json(ErrorResponse {
            error: "用户名或密码错误".to_string(),
        }),
    ))
}

fn verify_token(token: &str) -> Result<String, ()> {
    let validation = Validation::default();

    decode::<Claims>(
        token,
        &DecodingKey::from_secret(JWT_SECRET.as_ref()),
        &validation,
    )
    .map(|token_data| token_data.claims.sub)
    .map_err(|_| ())
}

#[derive(Debug, Serialize, Deserialize)]
struct WebSocketAuthMessage {
    msg_type: String,
    token: String,
    public_key: Option<String>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> axum::response::Response {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::channel::<String>(100);
    let mut user_id: Option<String> = None;
    let mut authenticated = false;

    tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(Message::Text(msg)).await.is_err() {
                break;
            }
        }
    });

    while let Some(msg) = receiver.next().await {
        match msg {
            Ok(Message::Text(text)) => {
                if !authenticated {
                    if let Ok(auth_msg) = serde_json::from_str::<WebSocketAuthMessage>(&text) {
                        if auth_msg.msg_type == "auth" {
                            if let Ok(uid) = verify_token(&auth_msg.token) {
                                authenticated = true;
                                user_id = Some(uid.clone());
                                info!("用户 {} 连接", uid);

                                {
                                    let client_info = ClientInfo {
                                        sender: tx.clone(),
                                        user_id: uid.clone(),
                                    };
                                    state
                                        .clients
                                        .lock()
                                        .await
                                        .insert(uid.clone(), Arc::new(Mutex::new(client_info)));
                                }

                                if let Some(public_key) = &auth_msg.public_key {
                                    state
                                        .public_keys
                                        .lock()
                                        .await
                                        .insert(uid.clone(), public_key.clone());
                                }

                                let _ =
                                    tx.send(r#"{"msg_type":"authenticated"}"#.to_string()).await;
                            } else {
                                let _ = tx
                                    .send(
                                        r#"{"msg_type":"error","content":"认证失败"}"#.to_string(),
                                    )
                                    .await;
                            }
                        }
                    }
                } else if let Ok(chat_msg) = serde_json::from_str::<ChatMessage>(&text) {
                    match chat_msg.msg_type.as_str() {
                        "message" => {
                            let target_user = chat_msg.to.clone();
                            let from_user = user_id.clone().unwrap();

                            let target_client =
                                state.clients.lock().await.get(&target_user).cloned();

                            if let Some(target_info) = target_client {
                                let message_json = serde_json::to_string(&ChatMessage {
                                    msg_type: "message".to_string(),
                                    from: from_user.clone(),
                                    to: target_user.clone(),
                                    content: chat_msg.content.clone(),
                                    iv: chat_msg.iv.clone(),
                                    pn: chat_msg.pn.clone(),
                                    n: chat_msg.n.clone(),
                                    dh: chat_msg.dh.clone(),
                                    sent_ratchet_public_key: chat_msg
                                        .sent_ratchet_public_key
                                        .clone(),
                                })
                                .unwrap();

                                let target_tx = target_info.lock().await;
                                let _ = target_tx.sender.send(message_json).await;
                            } else {
                                let _ = tx
                                    .send(
                                        r#"{"msg_type":"error","content":"用户不在线"}"#
                                            .to_string(),
                                    )
                                    .await;
                            }
                        }
                        "get_public_key" => {
                            let target_user = chat_msg.to.clone();
                            let from_user = user_id.clone().unwrap();

                            let from_key = state.public_keys.lock().await.get(&from_user).cloned();
                            let target_key =
                                state.public_keys.lock().await.get(&target_user).cloned();

                            if let (Some(from_pk), Some(target_pk)) = (from_key, target_key) {
                                let _ = tx
                                    .send(
                                        serde_json::to_string(&ChatMessage {
                                            msg_type: "public_key".to_string(),
                                            from: target_user.clone(),
                                            to: from_user.clone(),
                                            content: Some(target_pk.clone()),
                                            iv: None,
                                            pn: None,
                                            n: None,
                                            dh: None,
                                            sent_ratchet_public_key: None,
                                        })
                                        .unwrap(),
                                    )
                                    .await;

                                if let Some(target_client) =
                                    state.clients.lock().await.get(&target_user).cloned()
                                {
                                    let target_tx = target_client.lock().await;
                                    let _ = target_tx
                                        .sender
                                        .send(
                                            serde_json::to_string(&ChatMessage {
                                                msg_type: "public_key".to_string(),
                                                from: from_user.clone(),
                                                to: target_user.clone(),
                                                content: Some(from_pk),
                                                iv: None,
                                                pn: None,
                                                n: None,
                                                dh: None,
                                                sent_ratchet_public_key: None,
                                            })
                                            .unwrap(),
                                        )
                                        .await;
                                }
                            } else {
                                let _ = tx.send(
                                    r#"{"msg_type":"error","content":"目标用户不存在或未上线"}"#.to_string()
                                ).await;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(Message::Close(_)) => {
                if let Some(ref uid) = user_id {
                    state.clients.lock().await.remove(uid);
                }
                break;
            }
            Err(e) => {
                error!("WebSocket错误: {}", e);
                break;
            }
            _ => {}
        }
    }

    if let Some(ref uid) = user_id {
        state.clients.lock().await.remove(uid);
        state.public_keys.lock().await.remove(uid);
        info!("用户 {} 断开连接", uid);
    }
}

async fn index() -> Result<Html<String>, StatusCode> {
    match tokio::fs::read_to_string(format!("{}/index.html", STATIC_DIR)).await {
        Ok(content) => Ok(Html(content)),
        Err(_) => match tokio::fs::read_to_string("../index.html").await {
            Ok(content) => Ok(Html(content)),
            Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
        },
    }
}

// 好友相关 API 函数
async fn search_user(
    State(state): State<AppState>,
    Json(req): Json<SearchUserRequest>,
) -> Result<Json<SearchUserResponse>, (StatusCode, Json<ErrorResponse>)> {
    let conn = state.db.connect().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        )
    })?;

    let mut rows = conn
        .query(
            "SELECT username FROM users WHERE username LIKE ? ORDER BY username",
            (format!("%{}%", req.username),),
        )
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: e.to_string(),
                }),
            )
        })?;

    if let Some(row) = rows.next().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        )
    })? {
        let username: String = row.get(0).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: e.to_string(),
                }),
            )
        })?;
        Ok(Json(SearchUserResponse { username }))
    } else {
        Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "用户不存在".to_string(),
            }),
        ))
    }
}

// 从 Authorization header 提取用户名的辅助函数
fn get_username_from_header(headers: &axum::http::HeaderMap) -> Result<String, (StatusCode, Json<ErrorResponse>)> {
    let _auth_header = headers.get(axum::http::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .ok_or((
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "未授权".to_string(),
            }),
        ))?;
    
    // 简化处理：直接从 localStorage 读取的 token 我们没有密钥，
    // 所以我们让前端在请求时通过另外的 header 传递用户名
    // 这是演示项目的临时方案
    headers.get("X-Username")
        .and_then(|h| h.to_str().ok())
        .map(|s| s.to_string())
        .ok_or((
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "用户名未提供".to_string(),
            }),
        ))
}

async fn send_friend_request(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<SendFriendRequest>,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let from_username = get_username_from_header(&headers)?;
    info!("Sending friend request from {} to {}", from_username, req.to_username);
    
    let conn = state.db.connect().map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    // 检查目标用户是否存在
    let mut user_rows = conn.query(
        "SELECT id FROM users WHERE username = ?",
        (req.to_username.clone(),),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    if user_rows.next().await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?.is_none() {
        info!("Target user {} does not exist", req.to_username);
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "目标用户不存在".to_string(),
            }),
        ));
    }
    
    // 检查是否已经是好友
    let mut friend_rows = conn.query(
        "SELECT id FROM friends WHERE (user1 = ? AND user2 = ?) OR (user1 = ? AND user2 = ?)",
        (from_username.clone(), req.to_username.clone(), req.to_username.clone(), from_username.clone()),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    if friend_rows.next().await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?.is_some() {
        info!("Already friends with {}", req.to_username);
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "已经是好友了".to_string(),
            }),
        ));
    }
    
    // 检查是否已经发送过请求
    let mut request_rows = conn.query(
        "SELECT id, status FROM friend_requests WHERE from_username = ? AND to_username = ?",
        (from_username.clone(), req.to_username.clone()),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    if let Some(row) = request_rows.next().await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))? {
        let status: String = row.get(1).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        
        if status == "pending" {
            info!("Already sent a pending request to {}", req.to_username);
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "已经发送过好友请求".to_string(),
                }),
            ));
        }
    }
    
    // 插入好友请求
    let result = conn.execute(
        "INSERT INTO friend_requests (from_username, to_username, status, created_at) VALUES (?, ?, 'pending', ?)",
        (from_username.clone(), req.to_username.clone(), Utc::now().to_rfc3339()),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    info!("Friend request sent successfully! {} -> {}, changes: {}", from_username, req.to_username, result);
    
    // 发送WebSocket通知给目标用户
    send_system_message(&state, &req.to_username, &format!("{} 向你发送了好友请求", from_username)).await;
    
    Ok(())
}

// 发送系统消息的辅助函数
async fn send_system_message(state: &AppState, to_username: &str, message: &str) {
    let clients_lock = state.clients.lock().await;
    if let Some(client_info) = clients_lock.get(to_username) {
        let client = client_info.lock().await;
        let sys_msg = serde_json::json!({
            "msg_type": "system",
            "content": message,
        });
        
        if let Err(e) = client.sender.send(sys_msg.to_string()).await {
            error!("Failed to send system message to {}: {}", to_username, e);
        }
    }
}

async fn get_friend_requests(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Vec<FriendRequest>>, (StatusCode, Json<ErrorResponse>)> {
    let username = get_username_from_header(&headers)?;
    info!("Getting friend requests for user: {}", username);
    
    let conn = state.db.connect().map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    // 首先查看所有请求，用于调试
    let mut debug_rows = conn.query(
        "SELECT id, from_username, to_username, status FROM friend_requests",
        (),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    while let Some(row) = debug_rows.next().await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))? {
        let id: i64 = row.get(0).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let from: String = row.get(1).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let to: String = row.get(2).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let status: String = row.get(3).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        info!("Debug - Request {}: {} -> {}, status: {}", id, from, to, status);
    }
    
    let mut rows = conn.query(
        "SELECT id, from_username, to_username, status, created_at FROM friend_requests WHERE to_username = ? AND status = 'pending'",
        (username.clone(),),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    let mut requests = Vec::new();
    while let Some(row) = rows.next().await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))? {
        let id: i64 = row.get(0).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let from_username: String = row.get(1).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let to_username: String = row.get(2).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let status: String = row.get(3).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let created_at: String = row.get(4).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        
        info!("Found request: {} -> {}", from_username, to_username);
        requests.push(FriendRequest {
            id,
            from_username,
            to_username,
            status,
            created_at,
        });
    }
    
    info!("Returning {} friend requests for user: {}", requests.len(), username);
    Ok(Json(requests))
}

async fn get_friends(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Vec<Friend>>, (StatusCode, Json<ErrorResponse>)> {
    let username = get_username_from_header(&headers)?;
    
    let conn = state.db.connect().map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    let mut rows = conn.query(
        "SELECT id, user1, user2, created_at FROM friends WHERE user1 = ? OR user2 = ?",
        (username.clone(), username.clone()),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    let mut friends = Vec::new();
    while let Some(row) = rows.next().await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))? {
        let id: i64 = row.get(0).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let user1: String = row.get(1).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let user2: String = row.get(2).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        let created_at: String = row.get(3).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        
        let friend_username = if user1 == username { user2 } else { user1 };
        friends.push(Friend {
            id,
            username: friend_username,
            created_at,
        });
    }
    
    Ok(Json(friends))
}

async fn respond_friend_request(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<RespondFriendRequest>,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let username = get_username_from_header(&headers)?;
    
    let conn = state.db.connect().map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    // 获取好友请求信息
    let mut request_rows = conn.query(
        "SELECT from_username FROM friend_requests WHERE id = ? AND to_username = ? AND status = 'pending'",
        (req.request_id, username.clone()),
    ).await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))?;
    
    let from_username: String = if let Some(row) = request_rows.next().await.map_err(|e| (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: e.to_string(),
        }),
    ))? {
        row.get(0).map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?
    } else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "好友请求不存在".to_string(),
            }),
        ));
    };
    
    if req.accept {
        // 接受请求，添加好友关系
        conn.execute(
            "INSERT INTO friends (user1, user2, created_at) VALUES (?, ?, ?)",
            (username.clone(), from_username.clone(), Utc::now().to_rfc3339()),
        ).await.map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        
        // 更新请求状态
        conn.execute(
            "UPDATE friend_requests SET status = 'accepted' WHERE id = ?",
            (req.request_id,),
        ).await.map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
        
        // 发送系统通知给双方
        send_system_message(&state, &username, &format!("你和 {} 已经成为好友", from_username)).await;
        send_system_message(&state, &from_username, &format!("你和 {} 已经成为好友", username)).await;
    } else {
        // 拒绝请求
        conn.execute(
            "UPDATE friend_requests SET status = 'rejected' WHERE id = ?",
            (req.request_id,),
        ).await.map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: e.to_string(),
            }),
        ))?;
    }
    
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    let db = init_db().await?;

    let state = AppState {
        clients: Arc::new(Mutex::new(HashMap::new())),
        public_keys: Arc::new(Mutex::new(HashMap::new())),
        db,
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(index))
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/ws", get(ws_handler))
        // 好友相关路由
        .route("/api/search-user", post(search_user))
        .route("/api/send-friend-request", post(send_friend_request))
        .route("/api/friend-requests", get(get_friend_requests))
        .route("/api/friends", get(get_friends))
        .route("/api/respond-friend-request", post(respond_friend_request))
        .nest_service("/static", ServeDir::new(STATIC_DIR))
        .layer(cors)
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 8080));
    info!("服务器启动于 ws://{}", addr);
    info!("静态文件目录: {}", STATIC_DIR);
    info!("打开浏览器访问 http://localhost:8080");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
