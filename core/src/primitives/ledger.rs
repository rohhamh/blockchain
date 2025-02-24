use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{Transaction, TrxChain};

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger(pub HashMap<super::PublicKey, TrxChain>);

impl Ledger {
    pub fn get_transactions(&mut self, identity: super::PublicKey) -> &mut TrxChain {
        self.0.entry(identity).or_default()
    }

    pub fn push_transaction(&mut self, identity: super::PublicKey, trx: Transaction) {
        self.0.entry(identity).or_default().push(trx)
    }
}
