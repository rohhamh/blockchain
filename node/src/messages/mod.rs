use crate::api::types::{Data, Message as ApiMessage};
use crate::network::types::Message as NetworkMessage;
use libcore::{crypto::keypair::Keypair, encode::serialize};

pub fn handle_incoming(incoming: Data, keypair: &mut Keypair, mut publish: impl FnMut(&[u8])) {
    match incoming.message {
        ApiMessage::MakeTransaction(ref message) => {
            if message.recipient.len() != 32 {
                let error = Box::from("invalid recipient address");
                let _ = incoming.message_channel.send(Err(error));
                return;
            }
        }
        ApiMessage::String(_) => todo!(),
    };
    let msg = NetworkMessage::from_api_message(&incoming.message, keypair);
    let serialized_msg = serialize(&msg).expect("couldn't encode");
    publish(&serialized_msg);

    let _ = incoming.message_channel.send(Ok(()));
    return;
}
