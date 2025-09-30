use crate::primitives::PublicKey;
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use std::{
    hash::Hash as HashTrait,
    time::{self, UNIX_EPOCH},
};

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
pub enum Version {
    One,
}

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
#[serde(transparent)]
pub struct Timestamp(pub u128);
impl Timestamp {
    pub fn now() -> Timestamp {
        Default::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
#[serde(transparent)]
pub struct PrevTrx(pub U256);

/// TrxData is the part of the transaction that is hashed and signed
#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
pub struct TrxData {
    /// Version of transaction, used for backward compatibility
    pub version: Version,

    /// Not used yet
    pub nonce: u128,

    /// Transfer amount
    pub amount: i128,

    /// U256 public key of recipient
    pub recipient: PublicKey,

    /// The hash of the previous transaction. In case of there being incoming transactions,
    /// this will be the hash of all the incoming transactions between the current outgoing one and
    /// the previous outgoing one sorted by timestamp
    pub prev_trx: Option<PrevTrx>,

    /// Time of creation
    pub timestamp: Timestamp,

    /// Arbitrary data
    pub data: Option<Vec<u8>>,
}

impl Default for Timestamp {
    fn default() -> Self {
        Self(
            time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_micros(),
        )
    }
}

impl TrxData {
    pub fn new(
        version: Version,
        nonce: u128,
        amount: i128,
        recipient: U256,
        timestamp: Timestamp,
        prev_trx: Option<PrevTrx>,
        data: Option<Vec<u8>>,
    ) -> Self {
        TrxData {
            version,
            nonce,
            amount,
            recipient,
            prev_trx,
            timestamp,
            data,
        }
    }
}
