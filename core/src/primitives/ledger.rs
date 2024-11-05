use std::collections::HashMap;

use primitive_types::{U256, U512};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger(pub HashMap<super::PublicKey, Vec<Trx>>);

#[derive(Debug, Serialize, Deserialize)]
pub struct Trx {
    pub sender: U256,
    pub recipient: U256,
    pub amount: i128,
    pub sender_signature: U512,
    pub witness_signature: U512,
    pub currency: String,
}

impl Ledger {
    pub fn get_transactions(&mut self, identity: super::PublicKey) -> &mut Vec<Trx> {
        self.0.entry(identity).or_default()
    }
}
