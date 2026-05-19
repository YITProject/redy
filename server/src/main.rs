mod authentication;
mod config;
mod database;
mod errors;
mod handlers;
mod models;

use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::{get, post, put};
use axum::Router;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
pub struct AppState {
    pub clients: Arc<Mutex<HashMap<String, Arc<Mutex<models::chat::ClientInfo>>>>>,
    pub public_keys: Arc<Mutex<HashMap<String, String>>>,
    pub database: Arc<turso::Database>,
}

async fn serve_frontend() -> Result<Html<String>, StatusCode> {
    match tokio::fs::read_to_string(format!("{}/index.html", config::STATIC_DIRECTORY)).await {
        Ok(content) => Ok(Html(content)),
        Err(_) => match tokio::fs::read_to_string("../index.html").await {
            Ok(content) => Ok(Html(content)),
            Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
        },
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new("info"))
        .init();

    let database = database::initialize_database().await?;

    let state = AppState {
        clients: Arc::new(Mutex::new(HashMap::new())),
        public_keys: Arc::new(Mutex::new(HashMap::new())),
        database: Arc::new(database),
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let application = Router::new()
        // 前端页面
        .route("/", get(serve_frontend))
        .nest_service("/static", ServeDir::new(config::STATIC_DIRECTORY))
        // API v1 - 认证
        .route(
            "/api/v1/auth/register",
            post(handlers::authentication::register),
        )
        .route("/api/v1/auth/login", post(handlers::authentication::login))
        // API v1 - 用户
        .route(
            "/api/v1/users/search",
            get(handlers::user::search_user),
        )
        // API v1 - 好友
        .route(
            "/api/v1/friends/requests",
            post(handlers::friend::send_friend_request).get(handlers::friend::get_pending_friend_requests),
        )
        .route(
            "/api/v1/friends/requests/:id",
            put(handlers::friend::respond_to_friend_request),
        )
        .route(
            "/api/v1/friends",
            get(handlers::friend::get_friend_list),
        )
        // WebSocket
        .route("/ws", get(handlers::websocket::websocket_handler))
        .layer(cors)
        .with_state(state);

    let address = SocketAddr::from(([0, 0, 0, 0], config::SERVER_PORT));
    info!("服务器启动于 ws://{}", address);
    info!("静态文件目录: {}", config::STATIC_DIRECTORY);
    info!("打开浏览器访问 http://localhost:{}", config::SERVER_PORT);

    let listener = tokio::net::TcpListener::bind(address).await?;
    axum::serve(listener, application).await?;

    Ok(())
}
