use std::sync::Arc;

use axum::{
    extract::{Query, State},
    response::IntoResponse,
    Json,
};
use libcore::primitives::PublicKey;
use serde::{Deserialize, Serialize};

use super::AppState;

pub async fn get_balance(
    State(state): State<Arc<AppState>>,
    Query(payload): Query<GetBalanceRequest>,
) -> impl IntoResponse {
    let blockchain = &state.blockchain.lock().await;
    let account = blockchain
        .get_ledger()
        .get_transactions(payload.identity)
        .map(|trxs| trxs.get_balance());

    let json = Json(GetBalanceResopnse { balance: account });
    json.into_response()
}

#[derive(Deserialize)]
pub struct GetBalanceRequest {
    identity: PublicKey,
}

#[derive(Serialize)]
pub struct GetBalanceResopnse {
    balance: Option<i128>,
}
