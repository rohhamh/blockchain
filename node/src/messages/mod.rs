use crate::api::types::ApiMessage;
use libcore::{
    crypto::{
        hash::{Digest, Sha3_256},
        keypair::Keypair,
    },
    encode::serialize,
    types::transaction,
};
use crate::network::types::Message as NetworkMessage;

pub fn handle_incoming(incoming: ApiMessage, keypair: &mut Keypair, mut publish: impl FnMut(&[u8])) {
    match incoming {
        ApiMessage::MakeTransaction(message) => {
            if message.recipient.len() != 32 {
                let error = Box::from("invalid recipient address");
                let _ = message.message_channel.send(Err(error));
                return;
            }
            let msg = NetworkMessage::from_api_message(message, keypair);
            let serialized_msg = serialize(&msg).expect("couldn't encode");
            publish(&serialized_msg);

            let _ = message.message_channel.send(Ok(()));
        }
        ApiMessage::String(_) => todo!(),
    }
}
