use anyhow::{bail, Result};
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use super::Transaction;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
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

    /// Iterates the chain from the end going back and returns received transactions which are not
    /// followed by any outgoing transactions
    /// Returns error if provided transaction is not found in chain
    pub fn get_unverified_incoming_trxs(
        &self,
        until_trx: Option<&Transaction>,
    ) -> Result<Option<Vec<&Transaction>>> {
        let last_idx = if let Some(t) = until_trx {
            let Some(idx) = self.chain.iter().position(|trx| trx == t) else {
                bail!("provided transaction not found in chain");
            };
            idx
        } else {
            self.chain.len()
        };

        if let Some(t) = self.chain[..last_idx].last() {
            if t.inner.amount > 0 {
                return Ok(None);
            }
        }

        let mut unverified_incoming_trxs = vec![];

        for t in self.chain[..last_idx].iter().rev() {
            if t.inner.amount > 0 {
                break;
            }
            unverified_incoming_trxs.push(t);
        }

        if unverified_incoming_trxs.is_empty() {
            return Ok(None);
        }

        Ok(Some(unverified_incoming_trxs))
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
