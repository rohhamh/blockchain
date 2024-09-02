use serde::{Deserialize, Serialize};

pub mod common;

pub mod block;
pub mod blockchain;
pub mod transaction;
pub use transaction::Transaction;

#[derive(Debug, Serialize, Deserialize)]
pub enum Message {
    Block(block::Block),
    Transaction(transaction::Transaction),
}
