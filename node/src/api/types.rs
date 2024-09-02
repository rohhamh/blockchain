use libcore::types::transaction::{self, TxData};
use libp2p::futures::channel::oneshot;
use std::error::Error;

#[derive(Debug)]
pub struct Transaction {
    pub recipient: Vec<u8>,
    pub amount: i128,
    pub fee: i128,
    pub data: Option<String>,
}

impl Transaction {
    pub fn new(recipient: Vec<u8>, amount: i128, fee: i128, data: Option<String>) -> Self {
        Transaction {
            recipient,
            amount,
            fee,
            data,
        }
    }
}

impl From<Transaction> for TxData {
    fn from(value: Transaction) -> Self {
        let hash: [u8; 32] = value
            .recipient
            .as_slice()
            .try_into()
            .expect("Expected 32 byte value");
        TxData::new(
            transaction::Version::One,
            0,
            value.amount,
            hash.into(),
            value.data.map(|d| d.as_bytes().to_vec()),
        )
    }
}

#[derive(Debug)]
pub struct Data {
    pub message: Message,
    pub message_channel: oneshot::Sender<Result<(), Box<dyn Error + Send + Sync>>>,
}

#[derive(Debug)]
pub enum Message {
    MakeTransaction(Transaction),
    String(String),
}
