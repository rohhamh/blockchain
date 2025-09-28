use std::sync::Arc;

use anyhow::{bail, Result};
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use crate::{
    common::{RocksDB, RocksDBPrefixes},
    rocksdb_make_key,
};

use super::Transaction;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct TrxChain {
    pub owner: U256,

    // #[serde(skip_serializing, skip_deserializing)]
    pub chain: Vec<Transaction>,

    #[serde(skip_serializing, skip_deserializing)]
    db: Option<Arc<RocksDB>>,
}

impl TrxChain {
    pub fn new(owner: U256, chain: Vec<Transaction>) -> Self {
        Self {
            owner,
            chain,
            db: None,
        }
    }

    pub fn with_storage(mut self, db: Arc<RocksDB>) -> Self {
        self.db = Some(db);
        self
    }

    fn db_trx_identity_prefix(&self) -> Vec<u8> {
        let mut key = [0u8; 32];
        self.owner.to_big_endian(&mut key);
        rocksdb_make_key!(RocksDBPrefixes::Transaction, &key)
    }

    fn db_trx_chain_item_key(&self, trx_hash: String) -> Vec<u8> {
        let mut key = [0u8; 32];
        self.owner.to_big_endian(&mut key);
        rocksdb_make_key!(RocksDBPrefixes::Transaction, &key, trx_hash.as_bytes())
    }

    pub fn get_chain(&self) -> Vec<Transaction> {
        if let Some(db) = self.db.as_ref() {
            let prefix = self.db_trx_identity_prefix();
            let iter = db.prefix_iterator(&prefix);
            let rows = iter
                .into_iter()
                .take_while(|r| {
                    let (k, _) = r.as_ref().expect("db iteration failure");
                    k.starts_with(&prefix)
                })
                .map(|r| r.unwrap());
            let trxs: Vec<_> = rows
                .map(|r| {
                    let (_, v) = r;
                    let trx: Transaction = bincode::deserialize(&v).expect("bad data in db");
                    trx
                })
                .collect();
            return trxs;
        }
        self.chain.clone()
    }

    pub fn push(&mut self, trx: Transaction) -> Result<()> {
        if let Some(db) = self.db.as_ref() {
            let Some(ref hash) = trx.hash else {
                bail!("can't save unhashed transactoins");
            };
            let key = self.db_trx_chain_item_key(hash.to_string());
            db.put(&key, bincode::serialize(&trx)?)?;
            return Ok(());
        }
        self.chain.push(trx);
        Ok(())
    }

    pub fn get_last(&self) -> Option<Transaction> {
        if let Some(db) = self.db.as_ref() {
            let prefix = self.db_trx_identity_prefix();
            let mut iter = db.prefix_iterator(&prefix);
            let mut last_trx: Option<Transaction> = None;
            while let Some(Ok((_, v))) = iter.next() {
                let trx: Transaction = bincode::deserialize(&v).expect("bad data in db");
                if last_trx.is_none()
                    || last_trx
                        .clone()
                        .is_some_and(|t| t.inner.timestamp < trx.inner.timestamp)
                {
                    last_trx = Some(trx);
                }
            }
            return last_trx;
        }
        let mut sorted_chain = self.chain.clone();
        sorted_chain.sort_by_key(|t| t.inner.timestamp.clone());
        sorted_chain.last().cloned()
    }

    /// Gets the previous transaction of the one passed in, in the chain.
    /// Note: This method isn't optimized
    pub fn get_prev(&self, trx: Transaction) -> Result<Option<Transaction>> {
        let chain = self.get_chain();
        let curr_trx_idx = chain
            .iter()
            .position(|t| t.hash.clone().unwrap() == trx.hash.clone().unwrap());

        if curr_trx_idx.is_none() {
            bail!("passed in transaction to get previous not found in the chain")
        }

        let curr_trx_idx = curr_trx_idx.unwrap();

        if curr_trx_idx == 0 {
            Ok(None)
        } else {
            Ok(Some(chain[curr_trx_idx - 1].clone()))
        }
    }

    /// Iterates the chain from the end going back and returns incoming transactions which are not
    /// followed by any outgoing transactions
    /// Returns error if provided transaction is not found in chain
    pub fn get_unverified_incoming_trxs(
        &self,
        until_trx: Option<&Transaction>,
    ) -> Result<Option<Vec<Transaction>>> {
        let chain = self.get_chain();
        let last_idx = if let Some(t) = until_trx {
            if let Some(idx) = chain.iter().position(|trx| trx == t) {
                idx
            } else {
                chain.len()
            }
        } else {
            chain.len()
        };

        if let Some(t) = chain[..last_idx].last() {
            if t.inner.amount > 0 {
                return Ok(None);
            }
        }

        let mut unverified_incoming_trxs = vec![];

        for t in chain[..last_idx].iter().rev() {
            if t.inner.amount > 0 {
                break;
            }
            unverified_incoming_trxs.push(t.clone());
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
        // self.chain[..last_outgoing_trx_idx + 1].iter()..map(|r| r.inner.amount).sum()
        -self
            .get_chain()
            .iter()
            .map(|r| r.inner.amount)
            .sum::<i128>()
    }
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use primitive_types::U256;
    use rocksdb::{DBWithThreadMode, MultiThreaded, Options, DB};

    use crate::primitives::{
        transaction::{TrxData, Version},
        Timestamp,
    };

    use super::{Transaction, TrxChain};

    fn u256_1() -> U256 {
        U256([1, 1, 1, 1])
    }

    fn u256_2() -> U256 {
        U256([2, 2, 2, 2])
    }

    fn db() -> DBWithThreadMode<MultiThreaded> {
        let db_path = format!(
            "/tmp/blockchain/rocksdb/{}-{}",
            chrono::Local::now().to_rfc3339(),
            &rand::random::<u32>()
        );
        DB::destroy(&Options::default(), &db_path).unwrap();
        DBWithThreadMode::open_default(&db_path).expect("failed to init db")
    }

    fn new_trx_chain_no_db() -> TrxChain {
        TrxChain::new(u256_1(), vec![])
    }

    fn new_trx_chain() -> TrxChain {
        TrxChain::new(u256_1(), vec![]).with_storage(Arc::new(db()))
    }

    fn sample_transaction() -> Transaction {
        let mut trx = Transaction::new_with_tx_data(TrxData {
            version: Version::One,
            nonce: 0,
            amount: 100,
            recipient: u256_2(),
            prev_trx: None,
            timestamp: Default::default(),
            data: None,
        });
        trx.sender = Some(u256_1());
        trx.hash().unwrap();
        trx
    }

    #[test]
    fn new() {
        let trx_chain = new_trx_chain_no_db();
        assert!(trx_chain.chain.is_empty());
        assert!(trx_chain.db.is_none());
    }

    #[test]
    fn with_storage() {
        let mut trx_chain = new_trx_chain_no_db();
        assert!(trx_chain.db.is_none());
        let db = Arc::new(db());
        trx_chain = trx_chain.with_storage(db);
        assert!(trx_chain.db.is_some());
    }

    #[test]
    fn push_and_get_last_no_db() {
        let mut trx_chain = new_trx_chain_no_db();
        let trx = sample_transaction();
        trx_chain.push(trx.clone()).unwrap();
        assert_eq!(trx_chain.get_last(), Some(trx));
    }

    #[test]
    fn push_and_get_last_db() {
        let mut trx_chain = new_trx_chain();
        let trx = sample_transaction();
        trx_chain.push(trx.clone()).unwrap();
        assert_eq!(trx_chain.get_last(), Some(trx));
    }

    #[test]
    fn get_chain_no_db() {
        let mut trx_chain = new_trx_chain_no_db();
        let trx1 = sample_transaction();
        let mut trx2 = sample_transaction();
        trx2.inner.nonce = 1;
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        let chain = trx_chain.get_chain();
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[0], trx1);
        assert_eq!(chain[1], trx2);
    }

    #[test]
    fn get_chain_db() {
        let mut trx_chain = new_trx_chain();
        let trx1 = sample_transaction();
        let mut trx2 = sample_transaction();
        trx2.inner.nonce = 1;
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        let chain = trx_chain.get_chain();
        assert_eq!(chain.len(), 2);
        assert!(chain.contains(&trx1));
        assert!(chain.contains(&trx2));
    }

    #[test]
    fn get_unverified_incoming_trxs() {
        let mut trx_chain = new_trx_chain_no_db();
        let mut trx1 = sample_transaction();
        trx1.inner.amount = -100;
        let mut trx2 = sample_transaction();
        trx2.inner.amount = -50;
        let mut trx3 = sample_transaction();
        trx3.inner.amount = 200;
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        trx_chain.push(trx3.clone()).unwrap();

        let unverified = trx_chain.get_unverified_incoming_trxs(None).unwrap();
        assert!(unverified.is_none());

        let mut trx4 = sample_transaction();
        trx4.inner.amount = -20;
        trx_chain.push(trx4.clone()).unwrap();

        let unverified = trx_chain
            .get_unverified_incoming_trxs(None)
            .unwrap()
            .unwrap();
        assert_eq!(unverified.len(), 1);
        assert_eq!(unverified[0], trx4);

        let trx5 = sample_transaction();
        trx_chain.push(trx5.clone()).unwrap();

        let unverified = trx_chain
            .get_unverified_incoming_trxs(Some(&trx5))
            .unwrap()
            .unwrap();

        assert_eq!(unverified.len(), 1);
        assert_eq!(unverified[0], trx4);

        let unverified = trx_chain
            .get_unverified_incoming_trxs(Some(&trx3))
            .unwrap()
            .unwrap();
        assert_eq!(unverified.len(), 2);
        assert_eq!(unverified[0], trx2);
        assert_eq!(unverified[1], trx1);
    }

    #[test]
    fn get_balance() {
        let mut trx_chain = new_trx_chain_no_db();
        let mut trx1 = sample_transaction();
        trx1.inner.amount = -100;
        let mut trx2 = sample_transaction();
        trx2.inner.amount = -50;
        let mut trx3 = sample_transaction();
        trx3.inner.amount = 200;
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        trx_chain.push(trx3.clone()).unwrap();

        assert_eq!(trx_chain.get_balance(), -50);
    }

    #[test]
    fn get_last_multiple() {
        let mut trx_chain = new_trx_chain();
        let trx1 = sample_transaction();
        let mut trx2 = sample_transaction();
        trx2.inner.nonce = 1;
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        assert_eq!(trx_chain.get_last(), Some(trx2));
    }

    #[test]
    fn get_last_multiple_unordered_timestamps() {
        let mut trx_chain = new_trx_chain();
        let trx1 = sample_transaction();
        let mut trx2 = sample_transaction();
        trx2.inner.nonce = 1;
        trx2.inner.timestamp = Timestamp(trx1.inner.timestamp.0 - 100);
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        assert_eq!(trx_chain.get_last(), Some(trx1));
    }

    #[test]
    fn get_last_multiple_no_db() {
        let mut trx_chain = new_trx_chain_no_db();
        let trx1 = sample_transaction();
        let mut trx2 = sample_transaction();
        trx2.inner.nonce = 1;
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        assert_eq!(trx_chain.get_last(), Some(trx2));
    }

    #[test]
    fn get_last_multiple_unordered_timestamps_no_db() {
        let mut trx_chain = new_trx_chain_no_db();
        let trx1 = sample_transaction();
        let mut trx2 = sample_transaction();
        trx2.inner.nonce = 1;
        trx2.inner.timestamp = Timestamp(trx1.inner.timestamp.0 - 100);
        trx_chain.push(trx1.clone()).unwrap();
        trx_chain.push(trx2.clone()).unwrap();
        assert_eq!(trx_chain.get_last(), Some(trx1));
    }
}
