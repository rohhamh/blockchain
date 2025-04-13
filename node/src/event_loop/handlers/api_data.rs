use std::sync::Arc;

use libcore::{
    crypto::keypair::Keypair,
    encode::serialize,
    primitives::{
        self, Blockchain, PeerToPeerMessage, PeerToPeerMessageKind, PublishMessage,
        PublishMessageKind,
    },
};
use tokio::sync::Mutex;

use crate::{
    api::{Command, Data},
    network::p2p::Swarm,
};

pub async fn handle_command(
    swarm: &mut Swarm,
    net: String,
    blockchain: &mut Arc<Mutex<Blockchain>>,
    keypair: &mut Keypair,
    message: Data,
) {
    let result = async {
        match message.command {
            Command::MakeTransaction(api_trx) => {
                if api_trx.recipient.len() != 32 {
                    return Err("invalid recipient address".into());
                }
                let mut tx = primitives::Transaction::new(
                    api_trx.into(),
                    None,
                    None,
                    None,
                    None,
                    "default".to_string(),
                );

                if let Err(error) = tx.sign_and_set_sender(keypair) {
                    return Err(Box::from(error.to_string()));
                }
                if let Err(error) = tx.hash() {
                    return Err(Box::from(error.to_string()));
                }
                let mut blockchain = blockchain.lock().await;
                let account_chain = blockchain.get_account_chain_mut();
                let Some(my_row) = account_chain
                    .get_account_row(&keypair.signing_key.verifying_key().as_bytes().into())
                else {
                    let error = "self account row not found";
                    tracing::error!(error);
                    return Err(error.into());
                };
                // FIXME: Temp solution until proper witness handling is added, we can't
                // really sign our transaction ourselves even if we are a witness
                if my_row.is_witness() {
                    tracing::debug!("signing as witness our own transaction");
                    let Ok(_signature) = tx.sign_as_witness(&mut keypair.signing_key) else {
                        return Err("error making witness signature".into());
                    };
                    tracing::trace!("serializing tx {tx:?}");
                    let msg = PublishMessage {
                        sender_pubkey: keypair.signing_key.verifying_key().as_bytes().into(),
                        message: PublishMessageKind::Transaction(tx.clone()),
                    };
                    let serialized_tx = match serialize(&msg) {
                        Ok(v) => v,
                        Err(e) => {
                            tracing::error!("error serializing transaction: {e}");
                            return Err("error serializing transaction".into());
                        }
                    };
                    tracing::debug!("publishing tx {tx:?} to net {}", net);
                    if let Err(err) = swarm.publish(&net, &serialized_tx) {
                        tracing::error!(
                            "error publishing trx {tx:?} with serialization {serialized_tx:?}: {err}"
                        );
                        return Err(format!("error publishing transaction: {err}").into());
                    }
                    blockchain
                        .get_ledger_mut()
                        .push_transaction(tx.sender.unwrap(), tx);
                    return Ok(());
                }
                let witness = account_chain.get_witness_row(my_row.group).unwrap();
                tracing::trace!("sending tx {tx:?} to witness {witness:?}");
                swarm.behaviour_mut().request_response.send_request(
                    &witness.as_libp2p_peer_id(),
                    PeerToPeerMessage {
                        sender_pubkey: keypair.signing_key.verifying_key().as_bytes().into(),
                        message: PeerToPeerMessageKind::TrxForSignature(tx),
                    },
                );
                Ok(())
            }
        }
    }
    .await;
    let _ = message.rsp.send(result);
}
