use axum::{
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};

use serde::{Deserialize, Serialize};

pub async fn start(address: &str, port: &str) {
    let app = Router::new()
        .route("/", get(root))
        .route("/make-transaction", post(make_transaction));
    let listener = tokio::net::TcpListener::bind(format!("{address}:{port}"))
        .await
        .unwrap();
    println!("HTTP server listening on {address}:{port}");
    axum::serve(listener, app).await.unwrap();
}

async fn root() -> &'static str {
    "Hello from blockchain API!"
}

async fn make_transaction(Json(payload): Json<MakeTransaction>) -> (StatusCode, Json<Transaction>) {
    (
        StatusCode::CREATED,
        Json(Transaction {
            id: None,
            name: "yo",
        }),
    )
}

#[derive(Deserialize)]
struct MakeTransaction {
    id: i32,
}

#[derive(Serialize)]
struct Transaction {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<i32>,
    name: &'static str,
}

