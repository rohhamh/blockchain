use std::error::Error;

use super::types::{Data, Message};

pub fn validate_api_message(incoming: &Data) -> Result<(), Box<dyn Error + Send + Sync>> {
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

