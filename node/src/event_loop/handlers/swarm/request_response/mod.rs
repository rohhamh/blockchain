use libcore::{
    crypto::keypair::{Keypair, Signature},
    encode::serialize,
    primitives::{self, AccountChain, AccountRow, Blockchain, PeerToPeerMessage, PublishMessage},
};
use libp2p::request_response;
use primitive_types::{U256, U512};
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::{common::add_self_account_row, network::p2p::Swarm};

pub async fn handle_request_response_event(
    swarm: &mut Swarm,
    net: &str,
    blockchain: Arc<Mutex<Blockchain>>,
    keypair: &mut Keypair,
    event: request_response::Event<PeerToPeerMessage, PeerToPeerMessage>,
) {
    if let request_response::Event::Message { peer, message } = event {
        match message {
            request_response::Message::Request {
                request_id: _,
                request,
                channel,
            } => match request {
                PeerToPeerMessage::Ok => {
                    _ = swarm
                        .behaviour_mut()
                        .request_response
                        .send_response(channel, PeerToPeerMessage::Ok);
                }
                PeerToPeerMessage::AccountChainSize(peer_account_table_len) => {
                    let blockchain = blockchain.clone().lock_owned().await;
                    let account_table_len = blockchain.get_account_chain().accounts().len();
                    tracing::info!("peer {peer} sent their account table len: {peer_account_table_len}, ours is {account_table_len}");
                    if <usize as Into<U512>>::into(account_table_len) < peer_account_table_len {
                        swarm
                            .behaviour_mut()
                            .request_response
                            .send_request(&peer, PeerToPeerMessage::AskForAccountChain);
                        tracing::info!("asked for AccountChain from {peer}");
                    }
                }
                PeerToPeerMessage::AskForAccountChain => {
                    tracing::info!("{peer} is asking for AccountChain");
                    let mut blockchain = blockchain.lock().await;
                    let account_table = blockchain.get_account_chain_mut();
                    _ = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage::AccountChain(account_table.accounts().clone()),
                    );
                    tracing::info!("sent our AccountChain to {peer}");
                }
                PeerToPeerMessage::AccountChain(their_account_table_rows) => {
                    tracing::info!("{peer} sent their AccountChain");
                    let mut blockchain = blockchain.lock().await;
                    let our_len = blockchain.get_account_chain().accounts().len();
                    if our_len < their_account_table_rows.len() {
                        blockchain.set_account_chain(AccountChain::new(their_account_table_rows));
                        tracing::info!("AccountChain updated to that of peer {peer}");
                    } else {
                        tracing::info!("{peer} sent their account table but ours wasn't updated");
                    }
                }
                PeerToPeerMessage::GetAccountChainSize => {
                    let blockchain = blockchain.lock().await;
                    _ = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage::AccountChainSize(
                            blockchain.get_account_chain().accounts().len().into(),
                        ),
                    );
                }
                PeerToPeerMessage::AskForSignature(tbs) => {
                    // TODO: Probably should take verification info to return a signature
                    tracing::debug!("{peer} asked for signature for tbs");
                    let result = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage::AccountChainWitnessSignature(
                            keypair.signing_key.sign(tbs.as_slice()).to_vec(),
                        ),
                    );
                    let _ = result.map_err(|_| {
                        tracing::error!("error responding {peer} with signature");
                    });
                }
                PeerToPeerMessage::AccountChainWitnessSignature(witness_signature) => {
                    tracing::info!("witness {peer} sent their signature");
                    let public_key: U256 = keypair.verifying_key.as_bytes().into();
                    let mut blockchain = blockchain.clone().lock_owned().await;
                    let account_table = blockchain.get_account_chain_mut();
                    let (group, group_id) = account_table.get_next_group_and_id();
                    // NOTE: What if group changes by the time signature arrives?
                    // TODO: Shouldn't peer_id of this message suffice for getting witness' id?
                    let witness_row = account_table
                        .get_account_row_by_group_and_group_id(group, 0)
                        .unwrap();
                    let account_row = AccountRow {
                        group,
                        id_in_group: group_id,
                        public_key,
                        foreign_platform_keys: vec![],
                        witness_signature: witness_signature.as_slice().into(),
                        witness_id: witness_row.public_key,
                    };
                    _ = add_self_account_row(swarm, net, blockchain, account_row);
                    tracing::info!("added self account row");
                }
                PeerToPeerMessage::TrxForSignature(mut tx) => {
                    // TODO: Maybe reject if we're not witness?
                    match serialize(&PublishMessage::Transaction(tx.clone())) {
                        Ok(tbs) => {
                            let Ok(signature) = tx.sign(&mut keypair.signing_key) else {
                                tracing::error!("error signing tx {tx:?}");
                                return;
                            };
                            let trx = primitives::Trx {
                                sender: tx.sender.unwrap(),
                                recipient: tx.inner.recipient,
                                amount: tx.inner.amount,
                                sender_signature: tx.signature.unwrap(),
                                witness_signature: signature.into(),
                                currency: "default".to_string(),
                            };
                            _ = swarm
                                .behaviour_mut()
                                .request_response
                                .send_response(channel, PeerToPeerMessage::SignedTrx(trx.clone()));
                            // TODO: Might change so that the trx owner publishes it instead
                            if let Err(err) = swarm.publish(net, &tbs) {
                                tracing::error!("error publishing trx {trx:?} with tbs {tbs:?}: {err}");
                                return;
                            }
                            let mut blockchain = blockchain.lock().await;
                            let ledger = blockchain.get_ledger_mut();
                            ledger.push_transaction(trx.sender, trx);
                        }
                        Err(err) => {
                            tracing::error!("error serializing trx {tx:?}: {err}");
                        }
                    };
                }
                PeerToPeerMessage::SignedTrx(trx) => {
                    let mut blockchain = blockchain.lock().await;
                    let ledger = blockchain.get_ledger_mut();
                    ledger.push_transaction(trx.sender, trx);
                }
            },
            request_response::Message::Response {
                request_id: _,
                response,
            } => match response {
                PeerToPeerMessage::AccountChain(their_account_table_rows) => {
                    tracing::info!("{peer} sent their AccountChain");
                    let mut blockchain = blockchain.lock().await;
                    let our_len = blockchain.get_account_chain().accounts().len();
                    if our_len < their_account_table_rows.len() {
                        blockchain.set_account_chain(AccountChain::new(their_account_table_rows));
                        tracing::info!("AccountChain updated according to peer {peer}");
                    } else {
                        tracing::info!("{peer} sent their account table but ours wasn't updated");
                    }
                }
                PeerToPeerMessage::AccountChainWitnessSignature(witness_signature) => {
                    tracing::info!("witness {peer} sent their signature");
                    let public_key: U256 = keypair.verifying_key.as_bytes().into();
                    let mut blockchain = blockchain.clone().lock_owned().await;
                    let account_table = blockchain.get_account_chain_mut();
                    let (group, group_id) = account_table.get_next_group_and_id();
                    // NOTE: What if group changes by the time signature arrives?
                    // TODO: Shouldn't peer_id of this message suffice for getting witness' id?
                    let witness_row = account_table
                        .get_account_row_by_group_and_group_id(group, 0)
                        .unwrap();
                    let account_row = AccountRow {
                        group,
                        id_in_group: group_id,
                        public_key,
                        foreign_platform_keys: vec![],
                        witness_signature: witness_signature.as_slice().into(),
                        witness_id: witness_row.public_key,
                    };
                    let add_result = add_self_account_row(swarm, net, blockchain, account_row);
                    if let Err(e) = add_result {
                        tracing::error!("error adding self account row: {e}");
                    } else {
                        tracing::info!("added self account row");
                    }
                }
                _ => tracing::info!("ignoring response {response:?}"),
            },
        }
    }
}
