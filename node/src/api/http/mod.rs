mod balance;
mod get_account_chain;
mod get_blockchain;
mod transaction;

use libcore::primitives::blockchain::Blockchain;

use std::sync::Arc;

use axum::{
    routing::{get, post},
    Router,
};

use super::types;
use tokio::sync::{mpsc, Mutex};
use tower_http::trace;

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
        .route("/transaction", post(transaction::make_transaction))
        .route("/list-transactions", get(transaction::list_transactions))
        .route("/blockchain", get(get_blockchain::get_blockchain))
        .route("/account-chain", get(get_account_chain::get_account_chain))
        .route("/balance", get(balance::get_balance))
        .layer(
            trace::TraceLayer::new_for_http()
                .make_span_with(trace::DefaultMakeSpan::new().level(tracing::Level::INFO))
                .on_response(trace::DefaultOnResponse::new().level(tracing::Level::INFO)),
        )
        .with_state(Arc::new(AppState { tx, blockchain }));

    axum::serve(listener, app).await.unwrap();
}

async fn root() -> &'static str {
    "Hello from blockchain API!"
}
