use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub enum Message {
    Transaction(Transaction)
}

type Transaction = libcore::types::transaction::Transaction;
