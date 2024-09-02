use std::{ops::Deref, sync::Arc};

use axum::{extract::State, response::IntoResponse, Json};

use super::AppState;

pub async fn get_blockchain(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let body = &state.blockchain.lock().await;
    let json = Json(body.deref());
    println!("Returning blockchain {:?}", json);
    json.into_response()
}
