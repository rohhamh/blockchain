use chrono::{self};
use ed25519_dalek::VerifyingKey;
use std::time::{SystemTime, UNIX_EPOCH};

use super::transaction::{self, Transaction, Version};

#[derive(Debug)]
struct Header {
    prev_block_hash: [u8; 32],
    merkle_root_hash: [u8; 32],
    timestamp: u128,
    difficulty_bits: u32,
    nonce: u32,
}

#[derive(Debug)]
pub struct Block {
    header: Header,
    transactions: Vec<Transaction>,
}

impl Block {
    fn new(transactions: Vec<Transaction>, block_hash: [u8; 32]) -> Self {
        let block_header = Header {
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_micros(),
            prev_block_hash: [0; 32],
            merkle_root_hash: [0; 32],
            difficulty_bits: 0,
            nonce: 0,
        };
        Block {
            transactions,
            header: block_header,
        }
    }

    pub fn genesis() -> Self {
        let recipient: &[u8; 32] = &[0; 32];
        let genesis_transaction = Transaction::new(
            Version::One,
            0,
            0,
            VerifyingKey::from_bytes(recipient).unwrap(),
            None,
            [0; 32],
        );
        Block {
            transactions: vec![genesis_transaction],
            header: Header {
                timestamp: chrono::DateTime::parse_from_rfc3339("2024-07-18T13:44:18+03:30")
                    .unwrap()
                    .timestamp_millis() as u128,
                prev_block_hash: [0; 32],
                merkle_root_hash: [0; 32],
                difficulty_bits: 0,
                nonce: 0,
            },
        }
    }
}
