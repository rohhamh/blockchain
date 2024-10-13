use serde::{Deserialize, Serialize};

pub mod hash;
pub use hash::*;

pub mod block;
pub use block::*;

pub mod blockchain;
pub use blockchain::*;

pub mod transaction;
pub use transaction::*;

pub mod account_table;
pub use account_table::*;

pub mod ledger;
pub use ledger::*;

#[derive(Debug, Serialize, Deserialize)]
pub enum Message {
    Block(block::Block),
    Transaction(transaction::Transaction),
}
