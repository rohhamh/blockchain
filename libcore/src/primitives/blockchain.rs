use std::{path::Path, sync::Arc};

use anyhow::Result;
use bincode::serialize;
use primitive_types::U256;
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
        self.account_chain = self.account_chain.with_storage(db);
        Ok(self)
    }

    pub fn add_blockchain(mut self, blockchain: &Blockchain) -> Result<Blockchain> {
        for a in blockchain.account_chain.accounts().iter() {
            let _ = self.account_chain.add(a.clone());
        }
        for (_k, v) in blockchain.ledger.ledger.iter() {
            for tx in v.chain.clone() {
                let _ = self.ledger.add_transactions(tx);
            }
        }
        Ok(self)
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

    pub fn get_difficulty(&self) -> U256 {
        U256::MAX / (u16::from(u8::MAX) * 200)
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
