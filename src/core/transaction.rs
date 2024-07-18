use super::blockchain::Blockchain;

type Hash = [u8; 32];

#[derive(Debug)]
pub enum Version {
    One,
}

#[derive(Debug)]
pub struct Input {
    trx: Hash,
    utxo: Option<Hash>,
}

impl Input {
    pub fn new(trx: Hash, utxo: Option<Hash>) -> Self {
        Input { trx, utxo }
    }
}

#[derive(Debug)]
pub struct Output {
    value: u64,
    destination: String,
}

impl Output {
    pub fn new(v: u64, destination: String) -> Self {
        Output {
            value: v,
            destination,
        }
    }
}

#[derive(Debug)]
pub struct Transaction {
    version: Version,
    hash: Hash,
    inputs: Vec<Input>,
    outputs: Vec<Output>,
}

impl Transaction {
    pub fn new(version: Version, inputs: Vec<Input>, outputs: Vec<Output>) -> Self {
        let hash: [u8; 32] = [0; 32];
        Transaction {
            version,
            hash,
            inputs,
            outputs,
        }
    }

    pub fn verify(self, blockchain: Blockchain) {
        todo!();
    }
}
