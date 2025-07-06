use anyhow::Result;
use libcore::primitives::transaction::{self, TrxData};
use libp2p::futures::channel::oneshot;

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

impl From<Transaction> for TrxData {
    fn from(value: Transaction) -> Self {
        TrxData::new(
            transaction::Version::One,
            0,
            value.amount,
            value.recipient.as_slice().into(),
            Default::default(),
            None,
            value.data.map(|d| d.as_bytes().to_vec()),
        )
    }
}

#[derive(Debug)]
pub struct Data {
    pub command: Command,
    pub rsp: oneshot::Sender<Result<()>>,
}

#[derive(Debug)]
pub enum Command {
    MakeTransaction(Transaction),
}
