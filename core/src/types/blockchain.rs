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

    pub fn get_difficulty(&self) -> u32 {
        0xFFFFFFFF
    }
}

impl Default for Blockchain {
    fn default() -> Self {
        Self::new()
    }
}
