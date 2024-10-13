use super::AccountRow;
use primitive_types::{U256, U512};

#[derive(Debug)]
pub struct Ledger {
    pub vec: Vec<LedgerItem>,
}

#[derive(Debug)]
pub struct LedgerItem {
    pub account: AccountRow,
    pub trxs: Vec<Trx>,
}

#[derive(Debug)]
pub struct Trx {
    pub sender: U256,
    pub recipient: U256,
    pub amount: i128,
    pub sender_signature: U512,
    pub observer_signature: U512,
    pub currency: String,
}
