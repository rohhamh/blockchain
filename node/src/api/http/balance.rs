use std::sync::Arc;

use axum::{
    extract::{Query, State},
    response::IntoResponse,
    Json,
};
use libcore::primitives::PublicKey;
use serde::Deserialize;

use super::AppState;

pub async fn get_balance(
    State(state): State<Arc<AppState>>,
    Query(payload): Query<GetBalance>,
) -> impl IntoResponse {
    let blockchain = &state.blockchain.lock().await;
    let account = blockchain
        .get_ledger()
        .get_transactions(payload.identity)
        .map(|trxs| trxs.get_balance());

    let json = Json(account);
    json.into_response()
}

#[derive(Deserialize)]
pub struct GetBalance {
    identity: PublicKey,
}
