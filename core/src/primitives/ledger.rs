use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{Transaction, TrxChain};

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger(pub HashMap<super::PublicKey, TrxChain>);

impl Ledger {
    pub fn new() -> Ledger {
        Ledger(HashMap::new())
    }

    pub fn get_transactions(&self, identity: super::PublicKey) -> Option<&TrxChain> {
        self.0.get(&identity)
    }

    pub fn push_transaction(&mut self, identity: super::PublicKey, trx: Transaction) {
        self.0.entry(identity).or_default().push(trx)
    }
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}
