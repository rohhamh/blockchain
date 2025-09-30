use primitive_types::{U256, U512};
use serde::{Deserialize, Serialize};

pub mod hash;
pub use hash::*;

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
pub enum PublishMessageKind {
    Transaction(Transaction),
    MultiTransaction(MultiTransaction),
    GetAccountChainSize,
    AskForAccountChain,
    GetLedgerSize,
    AskForLedger,
    AccountRow(AccountRow),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PublishMessage {
    pub sender_pubkey: PublicKey,
    pub message: PublishMessageKind,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum PeerToPeerMessageKind {
    Ok,
    Reject(String),
    GetAccountChainSize,
    AccountChainSize(U512),
    AskForAccountChain,
    AccountChain(Vec<AccountRow>),
    LedgerSize(U512),
    AskForLedger,
    Ledger(Ledger),
    AccountRowForSignature(AccountRow),
    SignedAccountRow(AccountRow),
    TrxForSignature(Transaction),
    MultiTrxForSignature(MultiTransaction),
    SignedTrx(Transaction),
    SignedMultiTrx(MultiTransaction),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PeerToPeerMessage {
    pub sender_pubkey: PublicKey,
    pub message: PeerToPeerMessageKind,
}
