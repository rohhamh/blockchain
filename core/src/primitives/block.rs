use super::hash::Hash;
use chrono::{self};
use primitive_types::U256;
use serde::{Deserialize, Serialize};
use sha3::{Digest, Sha3_256};

use super::transaction::{Transaction, TxData, VecMerkleHash, Version};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Header {
    pub hash: Hash,
    pub parent_hash: Hash,
    pub merkle_root_hash: Hash,
    pub timestamp: u128,
    pub difficulty_bits: U256,
    pub nonce: u128,
}

impl Header {
    pub fn new(
        hash: Hash,
        parent_hash: Hash,
        merkle_root_hash: Hash,
        timestamp: u128,
        difficulty_bits: U256,
        nonce: u128,
    ) -> Self {
        Header {
            hash,
            parent_hash,
            merkle_root_hash,
            timestamp,
            difficulty_bits,
            nonce,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    pub header: Header,
    pub transactions: Vec<Transaction>,
}

impl Block {
    pub fn new(header: Header, transactions: Vec<Transaction>) -> Self {
        Block {
            header,
            transactions,
        }
    }

    pub fn genesis() -> Self {
        let tx = TxData::new(Version::One, 0, 0, [0; 32].into(), None);
        let genesis_transaction = Transaction::new(tx, None, None, None, None, "default".to_owned());
        Block {
            transactions: vec![genesis_transaction],
            header: Header {
                hash: [0; 32].into(),
                timestamp: chrono::DateTime::parse_from_rfc3339("2024-07-18T13:44:18+03:30")
                    .unwrap()
                    .timestamp_millis() as u128,
                parent_hash: [0; 32].into(),
                merkle_root_hash: [0; 32].into(),
                difficulty_bits: 0.into(),
                nonce: 0,
            },
        }
    }

    pub fn verify_hash(&self) -> bool {
        let prev_block_hash: [u8; 32] = self.header.parent_hash.clone().into();
        let merkle_root_hash: [u8; 32] = self.transactions.get_merkle_root().into();
        let mined_data = [
            &self.header.nonce.to_be_bytes()[..],
            &prev_block_hash[..],
            &merkle_root_hash[..],
        ]
        .concat();
        let hash: [u8; 32] = Sha3_256::new().chain_update(mined_data).finalize().into();
        let hash: U256 = hash.into();
        hash == self.header.hash.clone().into() && hash < self.header.difficulty_bits
    }
}
