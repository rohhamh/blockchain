use primitive_types::{U256, U512};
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

pub type PublicKey = U256;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum PublishMessage {
    Block(block::Block),
    Transaction(transaction::Transaction),
    GetAccountTableSize,
    AskForAccountTable,
    AccountRow(AccountRow)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum PeerToPeerMessage {
    Ok,
    GetAccountTableSize,
    AccountTableSize(U512),
    AskForAccountTable,
    AccountTable(Vec<AccountRow>),
    AskForSignature(Vec<u8>),
    AccountTableWitnessSignature(Vec<u8>)
}
