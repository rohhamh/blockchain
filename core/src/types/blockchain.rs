use primitive_types::U256;

use super::block::Block;

#[derive(Debug)]
pub struct Blockchain {
    chain: Vec<Block>
}

impl Blockchain {
    pub fn new() -> Self {
        Blockchain {
            chain: vec![Block::genesis()]
        }
    }

    pub fn get_latest_block(&self) -> &Block {
        self.chain.last().unwrap()
    }

    pub fn get_difficulty(&self) -> U256 {
        U256::MAX / (u16::from(u8::MAX) * 100)
    }

    pub fn push_block(&mut self, block: Block) {
        self.chain.push(block)
    }
}

impl Default for Blockchain {
    fn default() -> Self {
        Self::new()
    }
}
