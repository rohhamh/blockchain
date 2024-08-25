use std::{error::Error, hash::Hash as HashTrait};

use super::blockchain::Blockchain;
use ed25519_dalek::{ed25519::signature::SignerMut, SigningKey};
use serde::{Deserialize, Serialize};
use serde_with::{serde_as, skip_serializing_none, Bytes};

type Hash = [u8; 32];

#[derive(Debug, Serialize, Deserialize, HashTrait)]
pub enum Version {
    One,
}

#[skip_serializing_none]
#[serde_as]
#[derive(Debug, Serialize, Deserialize, HashTrait)]
pub struct TxData {
    version: Version,
    nonce: u128,
    amount: i128,
    recipient: [u8; 32],
    data: Option<Vec<u8>>,
    #[serde_as(as = "Option<Bytes>")]
    signature: Option<[u8; 64]>,
}

impl TxData {
    pub fn new(
        version: Version,
        nonce: u128,
        amount: i128,
        recipient: [u8; 32],
        data: Option<Vec<u8>>,
        signature: Option<[u8; 64]>,
    ) -> Self {
        TxData {
            version,
            nonce,
            amount,
            recipient,
            data,
            signature,
        }
    }

    pub fn sign(&mut self, key: &mut SigningKey) -> Result<[u8; 64], Box<dyn Error>> {
        let serialized_self = crate::encode::serialize(self)?;
        let signature = key.sign(&serialized_self).to_bytes();
        self.signature = Some(signature);
        Ok(signature)
    }
}

#[derive(Debug, Serialize, Deserialize,)]
pub struct Transaction {
    inner: TxData,
    hash: Option<Hash>,
}

impl Transaction {
    pub fn new(inner: TxData, hash: Option<Hash>) -> Self {
        Transaction { inner, hash }
    }

    pub fn verify(self, blockchain: Blockchain) {
        todo!();
    }
}
