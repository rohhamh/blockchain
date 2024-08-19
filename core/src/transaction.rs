use super::blockchain::Blockchain;
use super::crypto;

type Hash = [u8; 32];

#[derive(Debug)]
pub enum Version {
    One,
}

#[derive(Debug)]
pub struct Transaction {
    version: Version,
    nonce: u128,
    amount: i128,
    recipient: crypto::keypair::VerifyingKey,
    data: Option<Vec<u8>>,
    hash: Hash,
}

impl Transaction {
    pub fn new(
        version: Version,
        nonce: u128,
        amount: i128,
        recipient: crypto::keypair::VerifyingKey,
        data: Option<Vec<u8>>,
        hash: Hash,
    ) -> Self {
        Transaction {
            version,
            nonce,
            amount,
            recipient,
            data,
            hash,
        }
    }

    pub fn verify(self, blockchain: Blockchain) {
        todo!();
    }
}
