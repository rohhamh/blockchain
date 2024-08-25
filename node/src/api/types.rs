use std::error::Error;

use libp2p::futures::channel::oneshot;

#[derive(Debug)]
pub struct Transaction {
    pub recipient: Vec<u8>,
    pub amount: i128,
    pub fee: i128,
    pub data: Option<String>,
}

impl Transaction {
    pub fn new(
        recipient: Vec<u8>,
        amount: i128,
        fee: i128,
        data: Option<String>,
    ) -> Self {
        Transaction {
            recipient,
            amount,
            fee,
            data,
        }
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
