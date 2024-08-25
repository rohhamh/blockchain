use std::error::Error;

use super::types::{Data, Message};

pub fn handle_incoming(incoming: Data) -> Result<(), Box<dyn Error>> {
    match incoming.message {
        Message::MakeTransaction(ref message) => {
            if message.recipient.len() != 32 {
                return Err("invalid recipient address".into())
            }
            Ok(())
        }
        Message::String(_) => todo!(),
    }
}

