//! koku — a tiny self-hosted study-time tracker.

use std::{net::SocketAddr, path::PathBuf};

#[tokio::main]
async fn main() {
    let db_path = std::env::var("KOKU_DB").unwrap_or_else(|_| "koku.sqlite3".to_string());
    let static_dir = PathBuf::from(
        std::env::var("KOKU_STATIC_DIR").unwrap_or_else(|_| "../frontend/public".to_string()),
    );
    let port: u16 = std::env::var("KOKU_PORT")
        .unwrap_or_else(|_| "8000".to_string())
        .parse()
        .expect("KOKU_PORT must be a number");

    let state = koku::api::AppState::open(&db_path).expect("database must open (and migrate)");
    let router = koku::api::router(state, static_dir);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind the port");
    println!("koku listening on http://{addr}");
    axum::serve(listener, router)
        .await
        .expect("server must not stop");
}
