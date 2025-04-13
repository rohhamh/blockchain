use std::path::Path;

use anyhow::Result;
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use super::{AccountChain, AccountRow, Ledger, PublicKey, Transaction};

#[derive(Debug, Serialize, Deserialize)]
pub struct Blockchain {
    account_chain: AccountChain,
    ledger: Ledger,
}

impl Blockchain {
    pub fn new() -> Self {
        Blockchain {
            account_chain: AccountChain::new(vec![]),
            ledger: Ledger::new(),
        }
    }

    pub fn with_genesis_state(mut self, state: Blockchain) -> Blockchain {
        self.account_chain = state.account_chain;
        self.ledger = state.ledger;
        self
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
