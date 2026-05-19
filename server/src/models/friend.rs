use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct FriendRequest {
    pub id: i64,
    pub from_username: String,
    pub to_username: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Friend {
    pub id: i64,
    pub username: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SendFriendRequestBody {
    pub to_username: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RespondFriendRequestBody {
    pub action: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SearchUserQuery {
    pub keyword: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UserSearchResponse {
    pub username: String,
}
