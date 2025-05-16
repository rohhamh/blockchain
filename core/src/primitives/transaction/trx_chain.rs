use primitive_types::U256;
use serde::{Deserialize, Serialize};

use super::Transaction;

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct TrxChain {
    pub owner: U256,
    pub chain: Vec<Transaction>,
}

impl TrxChain {
    pub fn new(owner: U256, chain: Vec<Transaction>) -> Self {
        Self { owner, chain }
    }

    pub fn push(&mut self, trx: Transaction) {
        self.chain.push(trx);
    }

    pub fn get_last(&self) -> Option<&Transaction> {
        self.chain.last()
    }

    // FIXME: is i128 enough?
    // calculate actual balance instead of summing amounts of sent transactions

    /// Finds the last transaction that was sent out and sums all transactions up until that point
    /// This means that any incoming transactions that are not followed by an outgoing one will be
    /// ignored. This is done to ensure consistency.
    pub fn get_balance(&self) -> i128 {
        // let last_outgoing_trx_idx = self.chain.iter().rposition(|r| r.inner.amount > 0);
        // let last_outgoing_trx_idx = match last_outgoing_trx_idx {
        //     Some(idx) => idx,
        //     None => return 0,
        // };
        // self.chain[..last_outgoing_trx_idx + 1].iter().map(|r| r.inner.amount).sum()
        -self.chain.iter().map(|r| r.inner.amount).sum::<i128>()
    }
}
