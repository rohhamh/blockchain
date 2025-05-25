use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{MultiTransaction, Transaction, TrxChain};

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger(pub HashMap<super::PublicKey, TrxChain>);

impl Ledger {
    pub fn new() -> Ledger {
        Ledger(HashMap::new())
    }

    pub fn get_transactions(&self, identity: super::PublicKey) -> Option<&TrxChain> {
        self.0.get(&identity)
    }

    fn push_transaction(&mut self, identity: super::PublicKey, trx: Transaction) {
        self.0.entry(identity).or_default().push(trx)
    }

    pub fn add_transactions(&mut self, mut trx: Transaction) {
        let sender = trx
            .sender
            .expect("tried adding trx without sender to ledger");
        let recipient = trx.inner.recipient;

        self.push_transaction(sender, trx.clone());

        trx.inner.amount *= -1;
        self.push_transaction(recipient, trx);
    }

    pub fn add_from_multi_transaction(&mut self, mtrx: MultiTransaction) {
        for mut trx in mtrx.trxs {
            match trx.kind {
                super::Kind::Payment | super::Kind::Fee => self.add_transactions(trx),
                super::Kind::Reward => {
                    trx.inner.amount *= -1;
                    self.push_transaction(trx.inner.recipient, trx);
                }
            }
        }
    }

    pub fn contains_account(&self, identity: super::PublicKey) -> bool {
        self.0.contains_key(&identity)
    }
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}
