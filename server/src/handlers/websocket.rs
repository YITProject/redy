use crate::authentication::verify_jwt;
use crate::config;
use crate::models::chat::{ChatMessage, ClientInfo, WebSocketAuthentication};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use futures_util::{SinkExt, StreamExt};
use serde_json;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
use tracing::{error, info};

use crate::AppState;

pub async fn websocket_handler(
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
        while let Some(message) = rx.recv().await {
            if sender.send(Message::Text(message)).await.is_err() {
                break;
            }
        }
    });

    while let Some(message) = receiver.next().await {
        match message {
            Ok(Message::Text(text)) => {
                if !authenticated {
                    if let Ok(auth_message) =
                        serde_json::from_str::<WebSocketAuthentication>(&text)
                    {
                        if auth_message.message_type == "auth" {
                            if let Ok(user_id_value) =
                                verify_jwt(&auth_message.token, config::JWT_SECRET)
                            {
                                authenticated = true;
                                user_id = Some(user_id_value.clone());
                                info!("用户 {} 连接", user_id_value);

                                {
                                    let client_info = ClientInfo {
                                        sender: tx.clone(),
                                        user_id: user_id_value.clone(),
                                    };
                                    state
                                        .clients
                                        .lock()
                                        .await
                                        .insert(
                                            user_id_value.clone(),
                                            Arc::new(Mutex::new(client_info)),
                                        );
                                }

                                if let Some(public_key) = &auth_message.public_key {
                                    state
                                        .public_keys
                                        .lock()
                                        .await
                                        .insert(user_id_value.clone(), public_key.clone());
                                }

                                let _ = tx
                                    .send(r#"{"msg_type":"authenticated"}"#.to_string())
                                    .await;
                            } else {
                                let _ = tx
                                    .send(
                                        r#"{"msg_type":"error","content":"认证失败"}"#
                                            .to_string(),
                                    )
                                    .await;
                            }
                        }
                    }
                } else if let Ok(chat_message) = serde_json::from_str::<ChatMessage>(&text) {
                    match chat_message.message_type.as_str() {
                        "message" => {
                            let target_user = chat_message.to.clone();
                            let from_user = user_id.clone().unwrap();

                            let target_client =
                                state.clients.lock().await.get(&target_user).cloned();

                            if let Some(target_info) = target_client {
                                let message_json = serde_json::to_string(&ChatMessage {
                                    message_type: "message".to_string(),
                                    from: from_user.clone(),
                                    to: target_user.clone(),
                                    content: chat_message.content.clone(),
                                    initialization_vector: chat_message.initialization_vector.clone(),
                                    previous_number: chat_message.previous_number,
                                    message_number: chat_message.message_number,
                                    diffie_hellman: chat_message.diffie_hellman.clone(),
                                    sent_ratchet_public_key: chat_message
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
                            let target_user = chat_message.to.clone();
                            let from_user = user_id.clone().unwrap();

                            let from_key =
                                state.public_keys.lock().await.get(&from_user).cloned();
                            let target_key =
                                state.public_keys.lock().await.get(&target_user).cloned();

                            if let (Some(from_public_key), Some(target_public_key)) =
                                (from_key, target_key)
                            {
                                let _ = tx
                                    .send(
                                        serde_json::to_string(&ChatMessage {
                                            message_type: "public_key".to_string(),
                                            from: target_user.clone(),
                                            to: from_user.clone(),
                                            content: Some(target_public_key.clone()),
                                            initialization_vector: None,
                                            previous_number: None,
                                            message_number: None,
                                            diffie_hellman: None,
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
                                                message_type: "public_key".to_string(),
                                                from: from_user.clone(),
                                                to: target_user.clone(),
                                                content: Some(from_public_key),
                                                initialization_vector: None,
                                                previous_number: None,
                                                message_number: None,
                                                diffie_hellman: None,
                                                sent_ratchet_public_key: None,
                                            })
                                            .unwrap(),
                                        )
                                        .await;
                                }
                            } else {
                                let _ = tx
                                    .send(
                                        r#"{"msg_type":"error","content":"目标用户不存在或未上线"}"#
                                            .to_string(),
                                    )
                                    .await;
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
