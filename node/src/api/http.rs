use async_std::println;
use bs58;
use libp2p::futures::channel::oneshot;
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
    let recipient = match bs58::decode(payload.recipient).into_vec() {
        Ok(val) => val,
        Err(_) => return (StatusCode::BAD_REQUEST, "invalid recipient").into_response(),
    };

    let (send, rcv) = oneshot::channel();

    let trx =
        messages::Transaction::new(recipient, payload.amount, payload.fee, payload.data, send);
    if let Err(err) = state.tx.send(messages::Message::MakeTransaction(trx)).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    match rcv.await {
        Ok(val) => {
            if let Err(v) = val {
                return (StatusCode::BAD_REQUEST, v.to_string()).into_response();
            }
            (StatusCode::NO_CONTENT).into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR).into_response(),
    }
}

#[derive(Deserialize)]
struct MakeTransaction {
    recipient: String,
    amount: i128,
    fee: i128,
    data: Option<String>,
}
