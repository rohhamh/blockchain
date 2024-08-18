use std::sync::Arc;

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, IntoResponseParts, Response},
    routing::{get, post},
    Json, Router,
};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::messages;

#[derive(Debug)]
struct AppState {
    tx: mpsc::Sender<messages::Message>,
}

pub async fn start(address: &str, port: &str, tx: mpsc::Sender<messages::Message>) {
    let app = Router::new()
        .route("/", get(root))
        .route("/make-transaction", post(make_transaction))
        .with_state(Arc::new(AppState { tx }));

    let listener = tokio::net::TcpListener::bind(format!("{address}:{port}"))
        .await
        .unwrap();
    println!("HTTP server listening on {address}:{port}");

    axum::serve(listener, app).await.unwrap();
}

async fn root(State(state): State<Arc<AppState>>) -> &'static str {
    state
        .tx
        .send(messages::Message::String("Helloo!!!!!".to_string()))
        .await
        .unwrap();
    "Hello from blockchain API!"
}

async fn make_transaction(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<MakeTransaction>,
) -> Response {
    let receiver = match hex::decode(payload.receiver) {
        Ok(val) => val,
        Err(_) => return (StatusCode::BAD_REQUEST, String::from("bad receiver")).into_response(),
    };

    let trx = messages::Transaction::new(receiver, payload.amount, payload.fee, payload.data);
    match state
        .tx
        .send(messages::Message::MakeTransaction(trx.clone()))
        .await
    {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct MakeTransaction {
    receiver: String,
    amount: i128,
    fee: i128,
    data: Option<String>,
}
