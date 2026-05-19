use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::Html,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, net::SocketAddr, sync::Arc};
use tokio::sync::{mpsc, Mutex};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;
use tracing::{error, info};

const STATIC_DIR: &str = "dist";
const USE_STATIC_INCLUDE: bool = false;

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
}

#[derive(Clone)]
struct AppState {
    clients: Arc<Mutex<HashMap<String, Arc<Mutex<ClientInfo>>>>>,
    public_keys: Arc<Mutex<HashMap<String, String>>>,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let state = AppState {
        clients: Arc::new(Mutex::new(HashMap::new())),
        public_keys: Arc::new(Mutex::new(HashMap::new())),
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(index))
        .route("/ws", get(ws_handler))
        .nest_service("/static", ServeDir::new(STATIC_DIR))
        .layer(cors)
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 8080));
    info!("服务器启动于 ws://{}", addr);
    info!("静态文件目录: {}", STATIC_DIR);
    info!("使用静态包含: {}", USE_STATIC_INCLUDE);
    info!("打开浏览器访问 http://localhost:8080");

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn index() -> Result<Html<String>, axum::http::StatusCode> {
    if USE_STATIC_INCLUDE {
        Ok(Html(std::include_str!("../index.html").to_string()))
    } else {
        match tokio::fs::read_to_string(format!("{}/index.html", STATIC_DIR)).await {
            Ok(content) => Ok(Html(content)),
            Err(_) => {
                match tokio::fs::read_to_string("index.html").await {
                    Ok(content) => Ok(Html(content)),
                    Err(_) => Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR),
                }
            }
        }
    }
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
                if let Ok(chat_msg) = serde_json::from_str::<ChatMessage>(&text) {
                    match chat_msg.msg_type.as_str() {
                        "register" => {
                            user_id = Some(chat_msg.from.clone());
                            info!("用户 {} 连接", user_id.as_ref().unwrap());

                            {
                                let client_info = ClientInfo { sender: tx.clone() };
                                state.clients.lock().await.insert(
                                    user_id.as_ref().unwrap().clone(),
                                    Arc::new(Mutex::new(client_info)),
                                );
                            }

                            if let Some(public_key) = &chat_msg.content {
                                state
                                    .public_keys
                                    .lock()
                                    .await
                                    .insert(user_id.as_ref().unwrap().clone(), public_key.clone());
                            }

                            let _ = tx.send(r#"{"msg_type":"registered"}"#.to_string()).await;
                        }
                        "message" => {
                            let target_user = chat_msg.to.clone();
                            let from_user = chat_msg.from.clone();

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
                            let from_user = chat_msg.from.clone();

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
