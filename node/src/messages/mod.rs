use crate::api::messages::Message;
use libcore::{
    crypto::{
        hash::{Digest, Sha3_256},
        keypair::Keypair,
    },
    types::transaction,
};

pub fn handle_incoming(incoming: Message, keypair: &mut Keypair, mut publish: impl FnMut(&[u8])) {
    match incoming {
        Message::MakeTransaction(message) => {
            if message.recipient.len() != 32 {
                let error = Box::from("invalid recipient address");
                let _ = message.message_channel.send(Err(error));
                return;
            }

            let data_bytes = message.data.map(|data| data.as_bytes().to_vec());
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
            let serialized_tx_data = libcore::encode::serialize(&txdata).expect("couldn't encode");
            let signature = txdata.sign(&mut keypair.signing_key).unwrap();
            let hash: [u8; 32] = Sha3_256::new().chain_update(signature).finalize().into();
            let tx = transaction::Transaction::new(txdata, hash);
            let serialized_tx = libcore::encode::serialize(&tx).expect("couldn't encode");

            publish(&serialized_tx);
            let _ = message.message_channel.send(Ok(()));
        }
        Message::String(_) => todo!(),
    }
}
