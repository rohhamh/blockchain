use libcore::{
    crypto::keypair::{Keypair, Signature},
    encode::serialize,
    primitives::{
        AccountChain, AccountRow, Blockchain, PeerToPeerMessage, PeerToPeerMessageKind, PublicKey,
        PublishMessage, PublishMessageKind,
    },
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
                request:
                    PeerToPeerMessage {
                        sender_pubkey: peer_pubkey,
                        message,
                    },
                channel,
            } => match message {
                PeerToPeerMessageKind::Ok => {
                    _ = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage {
                            sender_pubkey: keypair.u256_pubkey(),
                            message: PeerToPeerMessageKind::Ok,
                        },
                    );
                }
                PeerToPeerMessageKind::AccountChainSize(peer_account_table_len) => {
                    let blockchain = blockchain.clone().lock_owned().await;
                    let account_table_len = blockchain.get_account_chain().accounts().len();
                    tracing::info!("peer {peer} sent their account table len: {peer_account_table_len}, ours is {account_table_len}");
                    if <usize as Into<U512>>::into(account_table_len) < peer_account_table_len {
                        swarm.behaviour_mut().request_response.send_request(
                            &peer,
                            PeerToPeerMessage {
                                sender_pubkey: keypair.u256_pubkey(),
                                message: PeerToPeerMessageKind::AskForAccountChain,
                            },
                        );
                        tracing::info!("asked for AccountChain from {peer}");
                    }
                }
                PeerToPeerMessageKind::AskForAccountChain => {
                    tracing::info!("{peer} is asking for AccountChain");
                    let mut blockchain = blockchain.lock().await;
                    let account_table = blockchain.get_account_chain_mut();
                    _ = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage {
                            sender_pubkey: keypair.u256_pubkey(),
                            message: PeerToPeerMessageKind::AccountChain(
                                account_table.accounts().clone(),
                            ),
                        },
                    );
                    tracing::info!("sent our AccountChain to {peer}");
                }
                PeerToPeerMessageKind::AccountChain(their_account_table_rows) => {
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
                PeerToPeerMessageKind::GetAccountChainSize => {
                    let blockchain = blockchain.lock().await;
                    _ = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage {
                            sender_pubkey: keypair.u256_pubkey(),
                            message: PeerToPeerMessageKind::AccountChainSize(
                                blockchain.get_account_chain().accounts().len().into(),
                            ),
                        },
                    );
                }
                PeerToPeerMessageKind::AskForSignature(tbs) => {
                    // TODO: Probably should take verification info to return a signature
                    tracing::debug!("{peer} asked for signature for tbs");
                    let result = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage {
                            sender_pubkey: keypair.u256_pubkey(),
                            message: PeerToPeerMessageKind::AccountChainWitnessSignature(
                                keypair.signing_key.sign(tbs.as_slice()).to_vec(),
                            ),
                        },
                    );
                    let _ = result.map_err(|_| {
                        tracing::error!("error responding {peer} with signature");
                    });
                }
                PeerToPeerMessageKind::TrxForSignature(mut tx) => {
                    // TODO: Maybe reject if we're not witness?
                    // And add proper verification of ledger of sender to ensure it has enough to
                    // spend

                    let bc = blockchain.lock().await;
                    let sender_chain = bc.get_ledger().get_transactions(peer_pubkey);
                    if let Err(e) = tx.verify_before_sign(sender_chain) {
                        let _ = swarm.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage {
                                sender_pubkey: keypair.u256_pubkey(),
                                message: PeerToPeerMessageKind::Reject(e.to_string()),
                            },
                        );
                        return;
                    }
                    let Ok(_signature) = tx.sign_as_witness(&mut keypair.signing_key) else {
                        tracing::error!("error signing tx {tx:?}");
                        return;
                    };
                    _ = swarm.behaviour_mut().request_response.send_response(
                        channel,
                        PeerToPeerMessage {
                            sender_pubkey: keypair.u256_pubkey(),
                            message: PeerToPeerMessageKind::SignedTrx(tx.clone()),
                        },
                    );
                    // TODO: Might change so that the trx owner publishes it instead
                    match serialize(&PublishMessage {
                        sender_pubkey: keypair.u256_pubkey(),
                        message: PublishMessageKind::Transaction(tx.clone()),
                    }) {
                        Ok(serialized_tx) => {
                            if let Err(err) = swarm.publish(net, &serialized_tx) {
                                tracing::error!(
                                    "error publishing tx {tx:?} with serialization {serialized_tx:?}: {err}"
                                );
                                return;
                            }
                            let mut blockchain = blockchain.lock().await;
                            let ledger = blockchain.get_ledger_mut();
                            ledger.push_transaction(tx.sender.unwrap(), tx);
                        }
                        Err(err) => {
                            tracing::error!("error serializing trx {tx:?}: {err}");
                        }
                    };
                }
                PeerToPeerMessageKind::SignedTrx(trx) => {
                    let mut blockchain = blockchain.lock().await;
                    let account_chain = blockchain.get_account_chain();
                    let identity: PublicKey = keypair.u256_pubkey();
                    let self_row = account_chain.get_account_row(&identity).unwrap();
                    let peer_tx_chain = blockchain.get_ledger().get_transactions(peer_pubkey);
                    if let Err(e) = trx.verify(
                        peer_tx_chain,
                        account_chain.get_witness_row(self_row.group).unwrap(),
                    ) {
                        tracing::info!("peer {peer} gave faulty trx {trx:?}, error: {e}");
                        return;
                    }
                    let ledger = blockchain.get_ledger_mut();
                    ledger.push_transaction(trx.sender.unwrap(), trx);
                }
                PeerToPeerMessageKind::AccountChainWitnessSignature(_vec) => unreachable!(),
                PeerToPeerMessageKind::Reject(_msg) => todo!(),
            },
            request_response::Message::Response {
                request_id: _,
                response:
                    PeerToPeerMessage {
                        sender_pubkey: _,
                        message,
                    },
            } => match message {
                PeerToPeerMessageKind::AccountChain(their_account_table_rows) => {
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
                PeerToPeerMessageKind::AccountChainWitnessSignature(witness_signature) => {
                    tracing::info!("witness {peer} sent their signature");
                    let public_key: U256 = keypair.signing_key.verifying_key().as_bytes().into();
                    let mut blockchain = blockchain.clone().lock_owned().await;
                    let account_table = blockchain.get_account_chain_mut();
                    let (group, group_id) = account_table.get_next_group_and_id();
                    // NOTE: What if group changes by the time signature arrives?
                    // TODO: Shouldn't peer_id of this message suffice for getting witness' id?
                    let witness_row = account_table.get_witness_row(group).unwrap();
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
                _ => tracing::info!("ignoring response {message:?}"),
            },
        }
    }
}
