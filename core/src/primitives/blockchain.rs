use std::collections::HashMap;
use std::error::Error;

use primitive_types::U256;
use serde::{Deserialize, Serialize};

use super::block::Block;
use super::hash::Hash;
use super::{AccountChain, AccountRow, Ledger};

#[derive(Debug, Serialize, Deserialize)]
pub struct Blockchain {
    chain: Vec<Block>,
    account_chain: AccountChain,
    ledger: Ledger,

    #[serde(skip_serializing)]
    chain_index: HashMap<Hash, (usize, Block)>,
}

impl Blockchain {
    pub fn new() -> Self {
        let mut blockchain = Blockchain {
            chain: Vec::new(),
            chain_index: HashMap::new(),
            account_chain: AccountChain::new(vec![]),
            ledger: Ledger(HashMap::new())
        };
        blockchain.push_block(Block::genesis()).unwrap();
        blockchain
    }

    pub fn get_latest_block(&self) -> Block {
        self.chain.last().unwrap().clone()
    }

    pub fn get_latest_account(&self) -> AccountRow {
        self.account_chain.accounts().last().unwrap().clone()
    }

    pub fn get_difficulty(&self) -> U256 {
        U256::MAX / (u16::from(u8::MAX) * 200)
    }

    pub fn push_block(&mut self, block: Block) -> std::result::Result<(), Box<dyn Error>> {
        if self.chain_index.contains_key(&block.header.hash) {
            return Err("already exists".into());
        }
        self.chain.push(block.clone());
        self.chain_index
            .insert(block.header.hash.clone(), (self.chain.len() - 1, block));
        Ok(())
    }

    pub fn get_block_by_hash(&self, hash: &Hash) -> Option<&Block> {
        if let Some((_, block)) = self.chain_index.get(hash) {
            return Some(block);
        }
        None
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

    pub fn replace_trailing_blocks(
        &mut self,
        from_block: &Block,
        mut new_blocks: Vec<Block>,
    ) -> Result<(), Box<dyn Error>> {
        // TODO: update index
        if let Some((idx, _)) = self.chain_index.get(&from_block.header.hash) {
            // TODO: idx + 1?
            self.chain.truncate(*idx);
            self.chain.append(&mut new_blocks);
            return Ok(());
        }
        Err("from_block not found".into())
    }
}

impl Default for Blockchain {
    fn default() -> Self {
        Self::new()
    }
}
