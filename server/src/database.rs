use tracing::info;
use turso::Builder;

pub async fn initialize_database() -> anyhow::Result<turso::Database> {
    let database = Builder::new_local("chat.db").build().await?;
    let connection = database.connect()?;

    connection
        .execute(
            "CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT UNIQUE NOT NULL,
                password_hash TEXT NOT NULL,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP
            )",
            (),
        )
        .await?;

    connection
        .execute(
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

    connection
        .execute(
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
    Ok(database)
}
