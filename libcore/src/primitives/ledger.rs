use std::{collections::HashMap, sync::Arc};

use bincode::serialize;
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use crate::{
    common::{RocksDB, RocksDBPrefixes},
    rocksdb_make_key,
};

use super::{MultiTransaction, PublicKey, Transaction, TrxChain};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ledger {
    pub ledger: HashMap<super::PublicKey, TrxChain>,

    #[serde(skip_serializing, skip_deserializing)]
    db: Option<Arc<RocksDB>>,
}

impl Ledger {
    pub fn new() -> Ledger {
        Ledger {
            ledger: HashMap::new(),
            db: None,
        }
    }

    pub fn with_storage(mut self, db: Arc<RocksDB>) -> Self {
        self.db = Some(db);
        self
    }

    fn db_trx_prefix() -> Vec<u8> {
        rocksdb_make_key!(RocksDBPrefixes::Transaction)
    }

    fn db_trx_identity_prefix(public_key: PublicKey) -> Vec<u8> {
        let mut key = [0u8; 32];
        public_key.to_big_endian(&mut key);
        rocksdb_make_key!(RocksDBPrefixes::Transaction, &key)
    }

    fn db_trx_chain_item_key(public_key: PublicKey, trx_hash: String) -> Vec<u8> {
        let mut key = [0u8; 32];
        public_key.to_big_endian(&mut key);
        rocksdb_make_key!(RocksDBPrefixes::Transaction, &key, trx_hash.as_bytes())
    }

    pub fn get_all_identities(&self) -> anyhow::Result<Vec<U256>> {
        if let Some(db) = self.db.as_ref() {
            let prefix = Self::db_trx_prefix();
            let iter = db.prefix_iterator(&prefix);
            let rows = iter
                .into_iter()
                .take_while(|r| {
                    let (k, _) = r.as_ref().expect("db iteration failure");
                    k.starts_with(&prefix)
                })
                .map(|r| r.unwrap().0);
            let trxs: Vec<_> = rows
                .map(|r| {
                    let mut key = [0u8; 32];
                    key.copy_from_slice(&r[2..34]);
                    super::PublicKey::from_big_endian(&key)
                })
                .collect();
            return Ok(trxs);
        }
        Ok(self.ledger.keys().cloned().collect())
    }

    pub fn get_ledger_copy(&self) -> anyhow::Result<Ledger> {
        let mut ledger = Ledger::new();
        let ids = self.get_all_identities()?;
        for id in ids {
            let trxs = self.get_transactions(id);
            if let Some(trxs) = trxs {
                for trx in trxs.get_chain() {
                    ledger.push_transaction(id, trx)?;
                }
            }
        }
        Ok(ledger)
    }

    pub fn add_from_ledger(&mut self, ledger: Ledger) -> anyhow::Result<()> {
        for id in ledger.get_all_identities().unwrap() {
            for tx in ledger.get_transactions(id).unwrap().chain {
                // TODO: is it ok if it errors?
                let subject_of_trx = if tx.inner.amount < 0 {
                    tx.inner.recipient
                } else {
                    tx.sender.unwrap()
                };
                if let Err(err) = self.push_transaction(subject_of_trx, tx) {
                    tracing::warn!("error adding transaction from another ledger: {err}")
                }
            }
        }
        Ok(())
    }

    pub fn get_transactions(&self, identity: super::PublicKey) -> Option<TrxChain> {
        if let Some(db) = self.db.as_ref() {
            let prefix = Self::db_trx_identity_prefix(identity);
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
            if trxs.is_empty() {
                return None;
            }
            return Some(TrxChain::new(identity, trxs));
        }
        self.ledger.get(&identity).cloned()
    }

    pub fn push_transaction(
        &mut self,
        identity: super::PublicKey,
        trx: Transaction,
    ) -> anyhow::Result<()> {
        if let Some(db) = self.db.as_ref() {
            let Some(ref hash) = trx.hash else {
                anyhow::bail!("can't save unhashed transactoins");
            };
            let key = Self::db_trx_chain_item_key(identity, hash.to_string());
            db.put(&key, serialize(&trx)?)?;
            return Ok(());
        }
        let entry = self.ledger.entry(identity).or_default();
        entry.owner = identity;
        entry.push(trx)
    }

    pub fn add_transactions(&mut self, mut trx: Transaction) -> anyhow::Result<()> {
        let sender = trx
            .sender
            .expect("tried adding trx without sender to ledger");
        let recipient = trx.inner.recipient;

        // NOTE: In self payments done for testing purposes, recipient and sender are the same
        // account, causing them to overwrite each other. To preserve the extra balance of sender
        // the recipient is added first
        trx.inner.amount *= -1;
        self.push_transaction(recipient, trx.clone())?;
        trx.inner.amount *= -1;
        self.push_transaction(sender, trx.clone())?;
        Ok(())
    }

    pub fn add_from_multi_transaction(&mut self, mtrx: MultiTransaction) -> anyhow::Result<()> {
        for mut trx in mtrx.trxs {
            match trx.kind {
                super::Kind::Payment | super::Kind::Fee => self.add_transactions(trx)?,
                super::Kind::Reward => {
                    trx.inner.amount *= -1;
                    self.push_transaction(trx.inner.recipient, trx)?
                }
            }
        }
        Ok(())
    }

    pub fn contains_account(&self, identity: super::PublicKey) -> bool {
        if let Some(db) = self.db.as_ref() {
            let prefix = Self::db_trx_identity_prefix(identity);
            let mut iter = db.prefix_iterator(prefix);
            return iter.next().is_some();
        }
        self.ledger.contains_key(&identity)
    }
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use primitive_types::U256;
    use rocksdb::{DBWithThreadMode, ErrorKind, MultiThreaded, Options, DB};

    use crate::primitives::{
        transaction::{Kind, TrxData, Version},
        MultiTransaction, Transaction,
    };

    use super::Ledger;

    fn u256_1() -> U256 {
        U256([1, 1, 1, 1])
    }

    fn u256_2() -> U256 {
        U256([2, 2, 2, 2])
    }

    fn u256_3() -> U256 {
        U256([3, 3, 3, 3])
    }

    fn db() -> DBWithThreadMode<MultiThreaded> {
        let db_path = format!(
            "/tmp/blockchain/rocksdb/{}-{}",
            chrono::Local::now().to_rfc3339(),
            &rand::random::<u32>()
        );
        if let Err(e) = DB::destroy(&Options::default(), &db_path) {
            if e.kind() != ErrorKind::IOError
                || !e.to_string().ends_with("No such file or directory")
            {
                panic!("failed to clean the rocksdb data directory before creating a new one: {e}");
            }
        }
        DBWithThreadMode::open_default(&db_path).expect("failed to init db")
    }

    fn new_ledger_no_db() -> Ledger {
        Ledger::new()
    }

    fn new_ledger_db() -> Ledger {
        Ledger::new().with_storage(Arc::new(db()))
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
        let ledger = new_ledger_no_db();
        assert!(ledger.ledger.is_empty());
    }

    #[test]
    fn add_transactions_no_db() {
        let mut ledger = new_ledger_no_db();
        let trx = sample_transaction();
        ledger.add_transactions(trx).unwrap();
        assert!(ledger.contains_account(u256_1()));
        assert!(ledger.contains_account(u256_2()));
        let sender_chain = ledger.get_transactions(u256_1()).unwrap();
        assert_eq!(sender_chain.chain.len(), 1);
        assert_eq!(sender_chain.chain[0].inner.amount, 100);
        let recipient_chain = ledger.get_transactions(u256_2()).unwrap();
        assert_eq!(recipient_chain.chain.len(), 1);
        assert_eq!(recipient_chain.chain[0].inner.amount, -100);
    }

    #[test]
    fn add_transactions_db() {
        let mut ledger = new_ledger_db();
        let trx = sample_transaction();
        ledger.add_transactions(trx.clone()).unwrap();
        let sender_chain = ledger.get_transactions(u256_1()).unwrap();
        assert_eq!(sender_chain.chain.len(), 1);
        assert_eq!(sender_chain.chain[0].inner.amount, 100);
        let recipient_chain = ledger.get_transactions(u256_2()).unwrap();
        assert_eq!(recipient_chain.chain.len(), 1);
        assert_eq!(recipient_chain.chain[0].inner.amount, -100);
    }

    #[test]
    fn add_from_multi_transaction_no_db() {
        let mut ledger = new_ledger_no_db();
        let payment_trx = sample_transaction();

        let mut fee_trx = sample_transaction();
        fee_trx.kind = Kind::Fee;
        fee_trx.inner.amount = 1;

        let mut reward_trx = sample_transaction();
        reward_trx.kind = Kind::Reward;
        reward_trx.inner.recipient = u256_3();
        reward_trx.inner.amount = 1;

        let mtrx = MultiTransaction::new(&[payment_trx, fee_trx, reward_trx]);
        ledger.add_from_multi_transaction(mtrx).unwrap();

        assert!(ledger.contains_account(u256_1()));
        assert!(ledger.contains_account(u256_2()));
        assert!(ledger.contains_account(u256_3()));

        let sender_chain = ledger.get_transactions(u256_1()).unwrap();
        assert_eq!(sender_chain.chain.len(), 2); // payment + fee

        let recipient_chain = ledger.get_transactions(u256_2()).unwrap();
        assert_eq!(recipient_chain.chain.len(), 2); // payment + fee (negated)

        let witness_chain = ledger.get_transactions(u256_3()).unwrap();
        assert_eq!(witness_chain.chain.len(), 1); // reward
        assert_eq!(witness_chain.chain[0].inner.amount, -1);
    }

    #[test]
    fn contains_account_db() {
        let mut ledger = new_ledger_db();
        let trx = sample_transaction();
        ledger.add_transactions(trx.clone()).unwrap();
        assert!(ledger.contains_account(u256_1()));
        assert!(ledger.contains_account(u256_2()));
        assert!(!ledger.contains_account(u256_3()));
    }

    #[test]
    fn add_from_multi_transaction_db() {
        let mut ledger = new_ledger_db();
        let payment_trx = sample_transaction();

        let mut fee_trx = sample_transaction();
        fee_trx.kind = Kind::Fee;
        fee_trx.inner.amount = 1;

        let mut reward_trx = sample_transaction();
        reward_trx.kind = Kind::Reward;
        reward_trx.inner.recipient = u256_3();
        reward_trx.inner.amount = 1;

        let mtrx = MultiTransaction::new(&[payment_trx, fee_trx, reward_trx]);
        ledger.add_from_multi_transaction(mtrx).unwrap();

        let sender_chain = ledger.get_transactions(u256_1()).unwrap();
        assert_eq!(sender_chain.chain.len(), 2); // payment + fee

        let recipient_chain = ledger.get_transactions(u256_2()).unwrap();
        assert_eq!(recipient_chain.chain.len(), 2); // payment + fee (negated)

        let witness_chain = ledger.get_transactions(u256_3()).unwrap();
        assert_eq!(witness_chain.chain.len(), 1); // reward
        assert_eq!(witness_chain.chain[0].inner.amount, -1);
    }

    #[test]
    fn with_storage() {
        let mut ledger = new_ledger_no_db();
        assert!(ledger.db.is_none());
        let db = Arc::new(db());
        ledger = ledger.with_storage(db);
        assert!(ledger.db.is_some());
    }

    #[test]
    fn get_all_identities_no_db() {
        let mut ledger = new_ledger_no_db();
        ledger.add_transactions(sample_transaction()).unwrap();
        let identities = ledger.get_all_identities().unwrap();
        assert_eq!(identities.len(), 2);
        assert!(identities.contains(&u256_1()));
        assert!(identities.contains(&u256_2()));
    }

    #[test]
    fn get_all_identities_db() {
        let mut ledger = new_ledger_db();
        ledger.add_transactions(sample_transaction()).unwrap();
        let identities = ledger.get_all_identities().unwrap();
        assert_eq!(identities.len(), 2);
        assert!(identities.contains(&u256_1()));
        assert!(identities.contains(&u256_2()));
    }

    #[test]
    fn contains_account_no_db() {
        let mut ledger = new_ledger_no_db();
        ledger.add_transactions(sample_transaction()).unwrap();
        assert!(ledger.contains_account(u256_1()));
        assert!(ledger.contains_account(u256_2()));
        assert!(!ledger.contains_account(u256_3()));
    }

    #[test]
    fn get_ledger_copy_no_db() {
        let mut ledger = new_ledger_no_db();
        ledger.add_transactions(sample_transaction()).unwrap();
        let ledger_copy = ledger.get_ledger_copy().unwrap();
        assert!(ledger_copy.contains_account(u256_1()));
        assert!(ledger_copy.contains_account(u256_2()));
        assert!(!ledger_copy.contains_account(u256_3()));
        let sender_chain = ledger_copy.get_transactions(u256_1()).unwrap();
        assert_eq!(sender_chain.chain.len(), 1);
        let recipient_chain = ledger_copy.get_transactions(u256_2()).unwrap();
        assert_eq!(recipient_chain.chain.len(), 1);
    }

    #[test]
    fn get_ledger_copy_db() {
        let mut ledger = new_ledger_db();
        ledger.add_transactions(sample_transaction()).unwrap();
        let ledger_copy = ledger.get_ledger_copy().unwrap();
        assert!(ledger_copy.contains_account(u256_1()));
        assert!(ledger_copy.contains_account(u256_2()));
        assert!(!ledger_copy.contains_account(u256_3()));
        let sender_chain = ledger_copy.get_transactions(u256_1()).unwrap();
        assert_eq!(sender_chain.chain.len(), 1);
        let recipient_chain = ledger_copy.get_transactions(u256_2()).unwrap();
        assert_eq!(recipient_chain.chain.len(), 1);
    }

    #[test]
    fn add_from_ledger() {
        let mut ledger1 = new_ledger_no_db();
        let mut ledger2 = new_ledger_no_db();
        let trx = sample_transaction();
        ledger2.add_transactions(trx).unwrap();
        ledger1.add_from_ledger(ledger2.clone()).unwrap();
        assert!(ledger2.contains_account(u256_1()));
        assert!(ledger2.contains_account(u256_2()));
        assert!(ledger1.contains_account(u256_1()));
        assert!(ledger1.contains_account(u256_2()));
        let sender_chain = ledger1.get_transactions(u256_1()).unwrap();
        assert_eq!(sender_chain.chain.len(), 1);
        let recipient_chain = ledger1.get_transactions(u256_2()).unwrap();
        assert_eq!(recipient_chain.chain.len(), 1);
    }
}
