use serde::{Deserialize, Serialize};

use crate::api::types::Message as ApiMessage;

use libcore::{
    crypto::{
        hash::{Digest, Sha3_256},
        keypair::Keypair,
    },
    types::transaction,
};
type Transaction = libcore::types::transaction::Transaction;

impl Message {
    pub fn from_api_message(value: &ApiMessage, keypair: &mut Keypair) -> Self {
        match value {
            ApiMessage::MakeTransaction(message) => {
                let data_bytes = message.data.clone().map(|data| data.as_bytes().to_vec());
                let mut txdata = transaction::TxData::new(
                    transaction::Version::One,
                    0,
                    message.amount,
                    message
                        .recipient
                        .as_slice()
                        .try_into()
                        .expect("Expected 32 byte value"),
                    data_bytes,
                    None,
                );
                let signature = txdata.sign(&mut keypair.signing_key).unwrap();
                let hash: [u8; 32] = Sha3_256::new().chain_update(signature).finalize().into();
                let tx = transaction::Transaction::new(txdata, hash);

                Message::Transaction(tx)
            }
            ApiMessage::String(_) => todo!(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub enum Message {
    Transaction(Transaction),
}
