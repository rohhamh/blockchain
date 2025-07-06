use crate::{
    common::{deserialize_vec_option, serialize_vec_option},
    primitives::PublicKey,
};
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

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
#[serde(transparent)]
pub struct PrevIncomingTrxHashes(pub U256);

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

    /// The hash of incoming transactions between the current outgoing one the previous outgoing one
    /// sorted by timestamp
    pub prev_incoming_trxs_hash: Option<PrevIncomingTrxHashes>,

    /// Time of creation
    pub timestamp: Timestamp,

    /// Arbitrary data
    #[serde(
        serialize_with = "serialize_vec_option",
        deserialize_with = "deserialize_vec_option"
    )]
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
        prev_outgoing_trxs_hash: Option<PrevIncomingTrxHashes>,
        data: Option<Vec<u8>>,
    ) -> Self {
        TrxData {
            version,
            nonce,
            amount,
            recipient,
            prev_incoming_trxs_hash: prev_outgoing_trxs_hash,
            timestamp,
            data,
        }
    }
}
