use std::sync::Arc;

use axum::{extract::State, response::IntoResponse, Json};

use super::AppState;

pub async fn get_blockchain(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let body = &state.blockchain.lock().await.copy_mem();
    let json = Json(body);
    json.into_response()
}
