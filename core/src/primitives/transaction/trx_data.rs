use primitive_types::U256;
use serde::{Deserialize, Serialize};
use crate::{common::{deserialize_vec_option, serialize_vec_option}, primitives::PublicKey};

use std::hash::Hash as HashTrait;

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
pub enum Version {
    One,
}

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
pub struct TrxData {
    pub version: Version,
    pub nonce: u128,
    pub amount: i128,
    pub recipient: PublicKey,
    #[serde(
        serialize_with = "serialize_vec_option",
        deserialize_with = "deserialize_vec_option"
    )]
    pub data: Option<Vec<u8>>,
}

impl TrxData {
    pub fn new(
        version: Version,
        nonce: u128,
        amount: i128,
        recipient: U256,
        data: Option<Vec<u8>>,
    ) -> Self {
        TrxData {
            version,
            nonce,
            amount,
            recipient,
            data,
        }
    }
}
