use std::{path::Path, sync::Arc};

use anyhow::Result;
use bincode::serialize;
use rocksdb::{Options, SliceTransform};
use serde::{Deserialize, Serialize};

use crate::common::RocksDB;

use super::{AccountChain, AccountRow, Ledger};

#[derive(Debug, Serialize, Deserialize)]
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

    pub fn add_blockchain(mut self, blockchain: &Blockchain) -> Blockchain {
        for a in blockchain.account_chain.accounts().iter() {
            let _ = self.account_chain.add(a.clone());
        }
        for (_k, v) in blockchain.ledger.ledger.iter() {
            for tx in v.chain.clone() {
                let _ = self.ledger.add_transactions(tx);
            }
        }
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
        let identities = self.ledger.get_all_identities().unwrap();
        bc.ledger.ledger = identities
            .iter()
            .map(|id| (*id, self.ledger.get_transactions(*id).unwrap()))
            .collect();
        bc
    }

    pub async fn save(&self) -> Result<()> {
        let db = self.db.as_ref().unwrap();
        db.clone()
            .put("account_chain", serialize(&self.account_chain)?)?;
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

    pub fn set_account_chain(&mut self, account_table: AccountChain) {
        self.account_chain = account_table;
    }

    pub fn get_ledger(&self) -> &Ledger {
        &self.ledger
    }

    pub fn get_ledger_mut(&mut self) -> &mut Ledger {
        &mut self.ledger
    }
}

impl Default for Blockchain {
    fn default() -> Self {
        Self::new()
    }
}
