use serde::{Deserialize, Serialize};

pub mod block;
pub mod blockchain;
pub mod transaction;

#[derive(Debug, Serialize, Deserialize)]
pub enum Message {
    Block(block::Block),
    Transaction(transaction::Transaction),
}
