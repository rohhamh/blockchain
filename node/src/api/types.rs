use std::error::Error;

use libp2p::futures::channel::oneshot;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct MakeTransaction {
    recipient: String,
    amount: i128,
    fee: i128,
    data: Option<String>,
}

#[derive(Debug)]
pub struct Transaction {
    pub recipient: Vec<u8>,
    pub amount: i128,
    pub fee: i128,
    pub data: Option<String>,
    pub message_channel: oneshot::Sender<Result<(), Box<dyn Error + Send + Sync>>>,
}

impl Transaction {
    pub fn new(
        recipient: Vec<u8>,
        amount: i128,
        fee: i128,
        data: Option<String>,
        message_channel: oneshot::Sender<Result<(), Box<dyn Error + Send + Sync>>>,
    ) -> Self {
        Transaction {
            recipient,
            amount,
            fee,
            data,
            message_channel,
        }
    }
}

#[derive(Debug)]
pub enum Message {
    MakeTransaction(Transaction),
    String(String),
}
