use std::collections::HashMap;
use std::error::Error;

use primitive_types::U256;
use serde::{Deserialize, Serialize};

use super::block::Block;
use super::common::Hash;

#[derive(Debug, Serialize, Deserialize)]
pub struct Blockchain {
    chain: Vec<Block>,

    #[serde(skip_serializing)]
    chain_index: HashMap<Hash, Block>
}

impl Blockchain {
    pub fn new() -> Self {
        Blockchain {
            chain: vec![Block::genesis()],
            chain_index: HashMap::new(),
        }
    }

    pub fn get_latest_block(&self) -> &Block {
        self.chain.last().unwrap()
    }

    pub fn get_difficulty(&self) -> U256 {
        U256::MAX / (u16::from(u8::MAX) * 100)
    }

    pub fn push_block(&mut self, block: Block) -> std::result::Result<(), Box<dyn Error>> {
        if self.chain_index.contains_key(&block.header.hash) {
            return Err("already exists".into())
        }
        self.chain.push(block.clone());
        self.chain_index.insert(block.header.hash.clone(), block);
        Ok(())
    }
}

impl Default for Blockchain {
    fn default() -> Self {
        Self::new()
    }
}
