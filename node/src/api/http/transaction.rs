use std::sync::Arc;

use libcore::primitives::{Kind, PublicKey};
use libp2p::futures::channel::oneshot;
use serde::Deserialize;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use super::{types, AppState};

pub async fn make_transaction(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<MakeTransaction>,
) -> Response {
    let recipient = match hex::decode(payload.recipient.clone()) {
        Ok(val) => val,
        Err(_) => return (StatusCode::BAD_REQUEST, "invalid recipient").into_response(),
    };
    tracing::info!("received transaction request to {}", payload.recipient);

    let (send, rcv) = oneshot::channel();

    let trx = types::Transaction::new(recipient, payload.amount, payload.data);
    let msg = types::Data {
        command: types::Command::MakeTransaction(trx),
        rsp: send,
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

pub async fn list_transactions(
    State(state): State<Arc<AppState>>,
    Query(payload): Query<ListTransactions>,
) -> Response {
    let bc = state.blockchain.lock().await;
    let mut trxs = bc.get_ledger().get_transactions(payload.identity);
    if let Some(kind) = payload.kind {
        trxs = trxs.map(|mut trxs| {
            trxs.chain = trxs
                .chain
                .iter()
                .filter(|i| i.kind == kind)
                .cloned()
                .collect();
            trxs
        })
    }
    Json(trxs).into_response()
}

#[derive(Deserialize)]
pub struct MakeTransaction {
    recipient: String,
    amount: i128,
    data: Option<String>,
}

#[derive(Deserialize)]
pub struct ListTransactions {
    identity: PublicKey,
    kind: Option<Kind>,
}
