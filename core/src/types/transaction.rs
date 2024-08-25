use std::{error::Error, hash::Hash as HashTrait};

use crate::crypto::keypair::Keypair;

use super::blockchain::Blockchain;
use ed25519_dalek::{ed25519::signature::SignerMut, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_with::{serde_as, skip_serializing_none, Bytes};
use sha3::{Digest, Sha3_256};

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
}

impl TxData {
    pub fn new(
        version: Version,
        nonce: u128,
        amount: i128,
        recipient: [u8; 32],
        data: Option<Vec<u8>>,
    ) -> Self {
        TxData {
            version,
            nonce,
            amount,
            recipient,
            data,
        }
    }
}

#[serde_as]
#[derive(Debug, Serialize, Deserialize)]
pub struct Transaction {
    pub inner: TxData,
    pub hash: Option<Hash>,
    #[serde_as(as = "Option<Bytes>")]
    signature: Option<[u8; 64]>,
    #[serde_as(as = "Option<Bytes>")]
    pub sender: Option<[u8; 32]>,
}

impl Transaction {
    pub fn new(
        inner: TxData,
        hash: Option<Hash>,
        signature: Option<[u8; 64]>,
        sender: Option<[u8; 32]>,
    ) -> Self {
        Transaction {
            inner,
            hash,
            signature,
            sender,
        }
    }

    pub fn sign_and_update(&mut self, key: &mut SigningKey) -> Result<[u8; 64], Box<dyn Error>> {
        let inner = crate::encode::serialize(&self.inner)?;
        let signature = key.sign(&inner).to_bytes();
        self.signature = Some(signature);
        Ok(signature)
    }

    pub fn sign_and_update_and_set_sender(
        &mut self,
        keypair: &mut Keypair,
    ) -> Result<[u8; 64], Box<dyn Error>> {
        let inner = crate::encode::serialize(&self.inner)?;
        let signature = keypair.signing_key.sign(&inner).to_bytes();
        self.signature = Some(signature);
        self.sender = Some(*keypair.verifying_key.as_bytes());
        Ok(signature)
    }

    pub fn hash(&mut self) -> Result<Hash, Box<dyn Error>> {
        let inner = crate::encode::serialize(&self.inner)?;
        let hash: [u8; 32] = Sha3_256::new().chain_update(inner).finalize().into();
        self.hash = Some(hash);
        Ok(hash)
    }

    pub fn verify(self) -> Result<(), Box<dyn Error>> {
        if self.sender.is_none() {
            return Err("No sender".into());
        }
        if self.signature.is_none() {
            return Err("No signature".into());
        }
        let inner = crate::encode::serialize(&self.inner)?;
        let verifying_key = VerifyingKey::from_bytes(&self.sender.unwrap())?;
        Ok(verifying_key.verify_strict(inner.as_slice(), &self.signature.unwrap().into())?)
    }
}
