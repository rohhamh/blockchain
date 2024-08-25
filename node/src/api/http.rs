use bs58;
use libp2p::futures::channel::oneshot;
use serde::Deserialize;
use std::sync::Arc;

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};

use tokio::sync::mpsc;

use super::types;

#[derive(Debug)]
struct AppState {
    tx: mpsc::Sender<types::Data>,
}

pub async fn start(listener: tokio::net::TcpListener, tx: mpsc::Sender<types::Data>) {
    let app = Router::new()
        .route("/", get(root))
        .route("/make-transaction", post(make_transaction))
        .with_state(Arc::new(AppState { tx }));

    axum::serve(listener, app).await.unwrap();
}

async fn root(State(state): State<Arc<AppState>>) -> &'static str {
    //let msg = types::Data {
    //    message: types::Message::String("Helloo!!!!!".to_string()),
    //};
    //state.tx.send(msg).await.unwrap();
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

    let trx = types::Transaction::new(recipient, payload.amount, payload.fee, payload.data);
    let msg = types::Data {
        message: types::Message::MakeTransaction(trx),
        message_channel: send,
    };
    if let Err(err) = state.tx.send(msg).await {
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
pub struct MakeTransaction {
    recipient: String,
    amount: i128,
    fee: i128,
    data: Option<String>,
}
