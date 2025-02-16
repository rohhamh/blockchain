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

pub mod account_chain;
pub use account_chain::*;

pub mod ledger;
pub use ledger::*;

pub type PublicKey = U256;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum PublishMessage {
    Block(block::Block),
    Transaction(transaction::Transaction),
    GetAccountChainSize,
    AskForAccountChain,
    AccountRow(AccountRow)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum PeerToPeerMessage {
    Ok,
    GetAccountChainSize,
    AccountChainSize(U512),
    AskForAccountChain,
    AccountChain(Vec<AccountRow>),
    AskForSignature(Vec<u8>),
    AccountChainWitnessSignature(Vec<u8>),
    // FIXME: Have either Transaction or Trx
    TrxForSignature(Transaction),
    SignedTrx(Trx),
}
