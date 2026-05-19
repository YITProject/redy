use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    #[serde(rename = "msg_type")]
    pub message_type: String,
    pub from: String,
    pub to: String,
    pub content: Option<String>,
    #[serde(rename = "iv")]
    pub initialization_vector: Option<String>,
    #[serde(rename = "pn")]
    pub previous_number: Option<u32>,
    #[serde(rename = "n")]
    pub message_number: Option<u32>,
    #[serde(rename = "dh")]
    pub diffie_hellman: Option<String>,
    #[serde(rename = "sent_ratchet_public_key")]
    pub sent_ratchet_public_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSocketAuthentication {
    #[serde(rename = "msg_type")]
    pub message_type: String,
    pub token: String,
    pub public_key: Option<String>,
}

pub struct ClientInfo {
    pub sender: mpsc::Sender<String>,
    pub user_id: String,
}
