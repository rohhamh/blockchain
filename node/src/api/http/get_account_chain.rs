use std::sync::Arc;

use axum::{extract::State, response::IntoResponse, Json};

use super::AppState;

pub async fn get_account_chain(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let blockchain = &state.blockchain.lock().await;
    let accuont_table = blockchain.get_account_chain();
    let json = Json(accuont_table);
    json.into_response()
}
