mod make_transaction;
mod get_blockchain;

use libcore::primitives::blockchain::Blockchain;
use make_transaction::make_transaction;

use std::sync::Arc;

use axum::{
    routing::{get, post},
    Router,
};

use tokio::sync::{mpsc, Mutex};

use super::types;

#[derive(Debug)]
struct AppState {
    tx: mpsc::Sender<types::Data>,
    blockchain: Arc<Mutex<Blockchain>>,
}

pub async fn start(
    listener: tokio::net::TcpListener,
    tx: mpsc::Sender<types::Data>,
    blockchain: Arc<Mutex<Blockchain>>,
) {
    let app = Router::new()
        .route("/", get(root))
        .route("/make-transaction", post(make_transaction))
        .route("/get-blockchain", get(get_blockchain::get_blockchain))
        .with_state(Arc::new(AppState { tx, blockchain }));

    axum::serve(listener, app).await.unwrap();
}

async fn root() -> &'static str {
    "Hello from blockchain API!"
}
