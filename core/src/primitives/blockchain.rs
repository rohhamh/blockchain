use std::collections::HashMap;
use std::path::Path;

use anyhow::{bail, Result};
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use super::hash::Hash;
use super::{AccountChain, AccountRow, Ledger};

#[derive(Debug, Serialize, Deserialize)]
pub struct Blockchain {
    account_chain: AccountChain,
    ledger: Ledger,
    storage: Option<BlockchainStorage>,

    // #[serde(skip_serializing)]
    // chain_index: HashMap<Hash, (usize, Block)>,
}

impl Blockchain {
    pub fn new() -> Self {
        let mut blockchain = Blockchain {
            // chain_index: HashMap::new(),
            account_chain: AccountChain::new(vec![]),
            ledger: Ledger(HashMap::new()),
            storage: None,
        };
        blockchain
    }

    pub fn with_storage<P: AsRef<Path>>(_storage_path: P) -> Result<Self> {
        todo!();
    }

    pub fn save(&self) -> Result<()> {
        todo!();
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
        if let Err(e) = self.save() {
            eprintln!("Failed to save blockchain after updating account chain: {}", e);
        }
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
