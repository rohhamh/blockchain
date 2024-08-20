use crate::{api::messages::Message, network::p2p::Swarm};
use libcore::{
    crypto::{
        self,
        hash::{Digest, Sha3_256},
    },
    transaction,
};
use libp2p::gossipsub::{MessageId, PublishError};

pub fn handle_incoming(
    incoming: Message,
    publiser: impl Fn(&[u8]) -> Result<MessageId, PublishError>,
) {
    match incoming {
        Message::MakeTransaction(message) => {
            let hash: [u8; 32] = Sha3_256::new()
                .chain_update(message.recipient.clone())
                .finalize()
                .into();

            if message.recipient.len() != 32 {
                let error = Box::from("invalid recipient address");
                let _ = message.message_channel.send(Err(error));
                return;
            }

            let data_bytes = message.data.map(|data| data.as_bytes().to_vec());
            let trx = transaction::Transaction::new(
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
            let _ = message.message_channel.send(Ok(()));
        }
        Message::String(_) => todo!(),
    };
}
