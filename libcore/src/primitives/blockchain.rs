use std::{path::Path, sync::Arc};

use anyhow::Result;
use bincode::serialize;
use rocksdb::{Options, SliceTransform};
use serde::{Deserialize, Serialize};

use crate::common::RocksDB;

use super::{AccountChain, AccountRow, Ledger};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Blockchain {
    account_chain: AccountChain,
    ledger: Ledger,

    #[serde(skip_serializing, skip_deserializing)]
    db: Option<Arc<RocksDB>>,
}

impl Blockchain {
    pub fn new() -> Self {
        Blockchain {
            account_chain: AccountChain::new(vec![]),
            ledger: Ledger::new(),
            db: None,
        }
    }

    pub fn with_genesis_state(mut self, state: Blockchain) -> Blockchain {
        self.account_chain = state.account_chain;
        self.ledger = state.ledger;
        self
    }

    pub fn with_storage<P: AsRef<Path>>(mut self, storage_path: P) -> Result<Self> {
        let mut db_options = Options::default();
        db_options.set_prefix_extractor(SliceTransform::create_fixed_prefix(1));
        db_options.create_if_missing(true);
        let db = Arc::new(RocksDB::open(
            &db_options,
            storage_path.as_ref().join("rocksdb"),
        )?);
        self.db = Some(db.clone());
        self.account_chain = self.account_chain.with_storage(db.clone());
        self.ledger = self.ledger.with_storage(db);
        Ok(self)
    }

    pub fn add_blockchain(mut self, blockchain: Blockchain) -> Blockchain {
        self.account_chain
            .add_from_chain(blockchain.account_chain)
            .unwrap();
        self.ledger
            .add_from_ledger(blockchain.ledger.clone())
            .unwrap();
        self
    }

    /// Loads db data into account_chain and ledger in memory and returns a new Blockchain instance
    /// (to be dropped after).
    /// Useful as a temporary work around to allow deserialization of the blockchain object as
    /// response in get-blockchain and the like's APIs.
    /// Should be used on a blockchain with storage.
    pub fn copy_mem(&self) -> Blockchain {
        let mut bc = Blockchain::new();
        let rows = self.account_chain.accounts();
        bc.account_chain = AccountChain::new(rows);
        bc.ledger = self.ledger.get_ledger_copy().unwrap();
        bc
    }

    pub async fn save(&self) -> Result<()> {
        let db = self.db.as_ref().unwrap();
        db.clone()
            .put("account_chain", serialize(&self.account_chain)?)?;
        db.clone().put("ledger", serialize(&self.ledger)?)?;
        Ok(())
    }

    pub fn get_latest_account(&self) -> AccountRow {
        self.account_chain.accounts().last().unwrap().clone()
    }

    pub fn get_account_chain(&self) -> &AccountChain {
        &self.account_chain
    }

    pub fn get_account_chain_mut(&mut self) -> &mut AccountChain {
        &mut self.account_chain
    }

    pub fn add_account_chain(&mut self, account_chain: AccountChain) -> Result<()> {
        self.account_chain.add_from_chain(account_chain)
    }

    pub fn get_ledger(&self) -> &Ledger {
        &self.ledger
    }

    pub fn get_ledger_mut(&mut self) -> &mut Ledger {
        &mut self.ledger
    }

    pub fn add_ledger(&mut self, ledger: Ledger) -> Result<()> {
        self.ledger.add_from_ledger(ledger)
    }
}

impl Default for Blockchain {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::primitives::{
        transaction::{TrxData, Version},
        Transaction,
    };
    use primitive_types::U256;

    fn u256_1() -> U256 {
        U256([1, 1, 1, 1])
    }

    fn u256_2() -> U256 {
        U256([2, 2, 2, 2])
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
        let blockchain = Blockchain::new();
        assert!(blockchain.account_chain.accounts().is_empty());
        assert!(blockchain.ledger.ledger.is_empty());
    }

    #[test]
    fn with_genesis_state() {
        let mut genesis_blockchain = Blockchain::new();
        let trx = sample_transaction();
        genesis_blockchain
            .get_ledger_mut()
            .add_transactions(trx)
            .unwrap();
        let account = AccountRow {
            group: 0,
            id_in_group: 0,
            public_key: u256_1(),
            witness_id: u256_2(),
            witness_signature: Default::default(),
            foreign_platform_keys: vec![],
            timestamp: Default::default(),
        };
        genesis_blockchain
            .get_account_chain_mut()
            .add(account)
            .unwrap();

        let blockchain = Blockchain::new().with_genesis_state(genesis_blockchain);
        assert!(!blockchain.account_chain.accounts().is_empty());
        assert!(!blockchain.ledger.ledger.is_empty());
    }

    #[test]
    fn copy_mem() {
        let mut blockchain = Blockchain::new();
        let trx = sample_transaction();
        blockchain.get_ledger_mut().add_transactions(trx).unwrap();
        let account = AccountRow {
            group: 0,
            id_in_group: 0,
            public_key: u256_1(),
            witness_id: u256_2(),
            witness_signature: Default::default(),
            foreign_platform_keys: vec![],
            timestamp: Default::default(),
        };
        blockchain.get_account_chain_mut().add(account).unwrap();

        let blockchain_copy = blockchain.copy_mem();
        assert!(blockchain_copy.get_account_chain().has(&u256_1()).unwrap());
        assert!(blockchain_copy.get_ledger().contains_account(u256_1()));
    }

    #[test]
    fn get_latest_account() {
        let mut blockchain = Blockchain::new();
        let account1 = AccountRow {
            group: 0,
            id_in_group: 0,
            public_key: u256_1(),
            witness_id: u256_2(),
            witness_signature: Default::default(),
            foreign_platform_keys: vec![],
            timestamp: Default::default(),
        };
        blockchain.get_account_chain_mut().add(account1).unwrap();

        let account2 = AccountRow {
            group: 0,
            id_in_group: 1,
            public_key: u256_2(),
            witness_id: u256_1(),
            witness_signature: Default::default(),
            foreign_platform_keys: vec![],
            timestamp: Default::default(),
        };
        blockchain
            .get_account_chain_mut()
            .add(account2.clone())
            .unwrap();

        let latest_account = blockchain.get_latest_account();
        assert_eq!(latest_account.public_key, account2.public_key);
    }

    #[test]
    fn add_blockchain() {
        let mut blockchain1 = Blockchain::new();
        let trx1 = sample_transaction();
        blockchain1.get_ledger_mut().add_transactions(trx1).unwrap();
        let account1 = AccountRow {
            group: 0,
            id_in_group: 0,
            public_key: u256_1(),
            witness_id: u256_2(),
            witness_signature: Default::default(),
            foreign_platform_keys: vec![],
            timestamp: Default::default(),
        };
        blockchain1.get_account_chain_mut().add(account1).unwrap();

        let mut blockchain2 = Blockchain::new();
        let trx2 = sample_transaction();
        blockchain2.get_ledger_mut().add_transactions(trx2).unwrap();
        let account2 = AccountRow {
            group: 0,
            id_in_group: 0,
            public_key: u256_2(),
            witness_id: u256_1(),
            witness_signature: Default::default(),
            foreign_platform_keys: vec![],
            timestamp: Default::default(),
        };
        blockchain2.get_account_chain_mut().add(account2).unwrap();

        let blockchain1 = blockchain1.add_blockchain(blockchain2);
        assert!(blockchain1.get_account_chain().has(&u256_1()).unwrap());
        assert!(blockchain1.get_account_chain().has(&u256_2()).unwrap());
        assert!(blockchain1.get_ledger().contains_account(u256_1()));
        assert!(blockchain1.get_ledger().contains_account(u256_2()));
    }

    #[tokio::test]
    async fn test_save_and_load() {
        let db_path = format!(
            "/tmp/blockchain/rocksdb/{}-{}",
            chrono::Local::now().to_rfc3339(),
            &rand::random::<u32>()
        );
        {
            let mut blockchain = Blockchain::new().with_storage(&db_path).unwrap();
            let trx = sample_transaction();
            blockchain.get_ledger_mut().add_transactions(trx).unwrap();
            let account = AccountRow {
                group: 0,
                id_in_group: 0,
                public_key: u256_1(),
                witness_id: u256_2(),
                witness_signature: Default::default(),
                foreign_platform_keys: vec![],
                timestamp: Default::default(),
            };
            blockchain.get_account_chain_mut().add(account).unwrap();
            blockchain.save().await.unwrap();
        }

        let blockchain2 = Blockchain::new().with_storage(&db_path).unwrap();
        assert!(blockchain2.get_ledger().contains_account(u256_1()));
        assert!(blockchain2.get_account_chain().has(&u256_1()).unwrap());
    }
}
