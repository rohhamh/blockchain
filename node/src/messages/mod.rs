use crate::api::messages::Message;
use libcore::{
    crypto::{
        self,
        hash::{Digest, Sha3_224, Sha3_256},
    },
    transaction,
};

pub fn handle_incoming(incoming: Message) {
    match incoming {
        Message::MakeTransaction(message) => {
            let hash: [u8; 32] = Sha3_256::new()
                .chain_update(message.recipient.clone())
                .finalize()
                .into();

            println!("recipient: {:?} {}", message.recipient, message.recipient.len());

            let data_bytes = message.data.map(|data| data.as_bytes().to_vec());
            transaction::Transaction::new(
                transaction::Version::One,
                0,
                message.amount,
                crypto::keypair::VerifyingKey::from_bytes(
                    message
                        .recipient
                        .as_slice()
                        .try_into()
                        .expect("Expected 32 byte value"),
                )
                .expect("Failed to parse recipient address"),
                data_bytes,
                hash,
            );
        }
        Message::String(_) => todo!(),
    };
}
