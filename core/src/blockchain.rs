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
}

impl Default for Blockchain {
    fn default() -> Self {
        Self::new()
    }
}
