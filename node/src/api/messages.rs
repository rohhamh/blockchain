use std::error::Error;

use libp2p::futures::channel::oneshot;

#[derive(Debug)]
pub struct Transaction {
    pub recipient: Vec<u8>,
    pub amount: i128,
    pub fee: i128,
    pub data: Option<String>,
    pub respond_to: oneshot::Sender<Result<(), Box<dyn Error>>>,
}

impl Transaction {
    pub fn new(
        recipient: Vec<u8>,
        amount: i128,
        fee: i128,
        data: Option<String>,
        respond_to: oneshot::Sender<Result<(), Box<dyn Error>>>,
    ) -> Self {
        Transaction {
            recipient,
            amount,
            fee,
            data,
            respond_to,
        }
    }
}

#[derive(Debug)]
pub enum Message {
    MakeTransaction(Transaction),
    String(String),
}
