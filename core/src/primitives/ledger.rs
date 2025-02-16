use std::collections::HashMap;

use primitive_types::{U256, U512};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger(pub HashMap<super::PublicKey, TrxChain>);

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct TrxChain {
    pub chain: Vec<Trx>
}

impl TrxChain {
    pub fn new(chain: Vec<Trx>) -> Self {
        Self { chain }
    }

    pub fn push(&mut self, trx: Trx) {
        self.chain.push(trx);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trx {
    pub sender: U256,
    pub recipient: U256,
    pub amount: i128,
    pub sender_signature: U512,
    pub witness_signature: U512,
    pub currency: String,
}

impl Ledger {
    pub fn get_transactions(&mut self, identity: super::PublicKey) -> &mut TrxChain {
        self.0.entry(identity).or_default()
    }

    pub fn push_transaction(&mut self, identity: super::PublicKey, trx: Trx) {
        self.0.entry(identity).or_default().push(trx)
    }
}
