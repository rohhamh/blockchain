use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Transaction {
    pub receiver: Vec<u8>,
    pub amount: i128,
    pub fee: i128,
    pub data: Option<String>,
}

impl Transaction {
    pub fn new(receiver: Vec<u8>, amount: i128, fee: i128, data: Option<String>) -> Self {
        Transaction {
            receiver,
            amount,
            fee,
            data,
        }
    }
}

#[derive(Debug)]
pub enum Message {
    MakeTransaction(Transaction),
    String(String),
}
