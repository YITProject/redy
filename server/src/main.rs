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
