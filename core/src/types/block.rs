use chrono::{self};
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use super::transaction::{Transaction, TxData, Version};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Header {
    pub hash: [u8; 32],
    pub prev_block_hash: [u8; 32],
    pub merkle_root_hash: [u8; 32],
    pub timestamp: u128,
    pub difficulty_bits: U256,
    pub nonce: u128,
}

impl Header {
    pub fn new(
        hash: [u8; 32],
        prev_block_hash: [u8; 32],
        merkle_root_hash: [u8; 32],
        timestamp: u128,
        difficulty_bits: U256,
        nonce: u128,
    ) -> Self {
        Header {
            hash,
            prev_block_hash,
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
        let tx = TxData::new(Version::One, 0, 0, [0; 32], None);
        let genesis_transaction = Transaction::new(tx, None, None, None);
        Block {
            transactions: vec![genesis_transaction],
            header: Header {
                hash: [0; 32],
                timestamp: chrono::DateTime::parse_from_rfc3339("2024-07-18T13:44:18+03:30")
                    .unwrap()
                    .timestamp_millis() as u128,
                prev_block_hash: [0; 32],
                merkle_root_hash: [0; 32],
                difficulty_bits: 0.into(),
                nonce: 0,
            },
        }
    }
}
