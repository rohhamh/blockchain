use libcore::{
    crypto::keypair::{Keypair, Signature},
    primitives::{
        AccountChain, AccountRow, Blockchain, MultiTransaction, PeerToPeerMessage,
        PeerToPeerMessageKind, PublicKey,
    },
};
use libp2p::request_response;
use primitive_types::{U256, U512};
use std::sync::Arc;
use tokio::sync::{mpsc::Sender, Mutex};

use crate::{common::add_self_account_row, network::p2p::Swarm};

pub async fn handle_request_response_event(
    swarm: &mut Swarm,
    net: &str,
    blockchain: Arc<Mutex<Blockchain>>,
    keypair: &mut Keypair,
    trx_pool: Sender<MultiTransaction>,
    event: request_response::Event<PeerToPeerMessage, PeerToPeerMessage>,
) {
    match event {
        request_response::Event::OutboundFailure {
            peer,
            request_id,
            error,
        } => {
            tracing::debug!(
                "outbound request failed: request_id: {request_id}, peer: {peer}, error: {error}"
            )
        }
        request_response::Event::InboundFailure {
            peer,
            request_id,
            error,
        } => {
            tracing::debug!(
                "inbound request failed: request_id: {request_id}, peer: {peer}, error: {error}"
            )
        }
        request_response::Event::ResponseSent { peer, request_id } => {
            tracing::debug!("request {request_id} sent to peer {peer}")
        }
        request_response::Event::Message { peer, message } => {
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
                            blockchain
                                .set_account_chain(AccountChain::new(their_account_table_rows));
                            tracing::info!("AccountChain updated to that of peer {peer}");
                        } else {
                            tracing::info!(
                                "{peer} sent their account table but ours wasn't updated"
                            );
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
                    PeerToPeerMessageKind::TrxForSignature(mut trx) => {
                        // TODO: Maybe reject if we're not witness?
                        // And add proper verification of ledger of sender to ensure it has enough to
                        // spend

                        let bc = blockchain.lock().await;
                        let sender_chain = bc.get_ledger().get_transactions(peer_pubkey);
                        if let Err(e) = trx.witness_verify_before_sign(sender_chain.as_ref()) {
                            let _ = swarm.behaviour_mut().request_response.send_response(
                                channel,
                                PeerToPeerMessage {
                                    sender_pubkey: keypair.u256_pubkey(),
                                    message: PeerToPeerMessageKind::Reject(e.to_string()),
                                },
                            );
                            return;
                        }
                        let Ok(_signature) = trx.sign_as_witness(&mut keypair.signing_key) else {
                            tracing::error!("error signing trx {trx:?}");
                            return;
                        };
                        tracing::debug!("returning signed trx: {trx:?}");
                        _ = swarm.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage {
                                sender_pubkey: keypair.u256_pubkey(),
                                message: PeerToPeerMessageKind::SignedTrx(trx.clone()),
                            },
                        );
                    }
                    PeerToPeerMessageKind::SignedTrx(_trx) => {
                        tracing::warn!("expected signed trx to always as response");
                    }
                    PeerToPeerMessageKind::AccountChainWitnessSignature(_vec) => {}
                    PeerToPeerMessageKind::Reject(_msg) => {}
                    PeerToPeerMessageKind::MultiTrxForSignature(multi_transaction) => {
                        let bc = blockchain.lock().await;
                        let sender_chain = bc.get_ledger().get_transactions(peer_pubkey);
                        let results: Result<Vec<_>, _> = multi_transaction
                            .trxs
                            .into_iter()
                            .map(|mut trx| {
                                trx.witness_verify_before_sign(sender_chain.as_ref())?;
                                if let Err(e) = trx.sign_as_witness(&mut keypair.signing_key) {
                                    tracing::error!("error signing trx {trx:?}");
                                    return Err(e);
                                };
                                Ok(trx)
                            })
                            .collect();
                        if let Err(err) = results {
                            let _ = swarm.behaviour_mut().request_response.send_response(
                                channel,
                                PeerToPeerMessage {
                                    sender_pubkey: keypair.u256_pubkey(),
                                    message: PeerToPeerMessageKind::Reject(err.to_string()),
                                },
                            );
                            return;
                        }

                        let signed_multi_trxs = MultiTransaction::new(&results.unwrap());
                        if let Err(e) = signed_multi_trxs
                            .verify_single_trx_with_fee_and_reward_before_sign(
                                bc.get_account_chain(),
                                sender_chain.as_ref(),
                            )
                        {
                            let _ = swarm.behaviour_mut().request_response.send_response(
                                channel,
                                PeerToPeerMessage {
                                    sender_pubkey: keypair.u256_pubkey(),
                                    message: PeerToPeerMessageKind::Reject(e.to_string()),
                                },
                            );
                            return;
                        }
                        tracing::debug!(
                            "returning signed multi signed_multi_trxs: {signed_multi_trxs:?}"
                        );
                        _ = swarm.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage {
                                sender_pubkey: keypair.u256_pubkey(),
                                message: PeerToPeerMessageKind::SignedMultiTrx(signed_multi_trxs),
                            },
                        );
                    }
                    PeerToPeerMessageKind::SignedMultiTrx(_multi_transaction) => {
                        unreachable!("expected signed trx to always as response")
                    }
                },
                request_response::Message::Response {
                    request_id: _,
                    response:
                        PeerToPeerMessage {
                            sender_pubkey,
                            message,
                        },
                } => match message {
                    PeerToPeerMessageKind::AccountChain(their_account_table_rows) => {
                        tracing::info!("{peer} sent their AccountChain");
                        let mut blockchain = blockchain.lock().await;
                        let our_len = blockchain.get_account_chain().accounts().len();
                        if our_len < their_account_table_rows.len() {
                            blockchain
                                .set_account_chain(AccountChain::new(their_account_table_rows));
                            tracing::info!("AccountChain updated according to peer {peer}");
                        } else {
                            tracing::info!(
                                "{peer} sent their account table but ours wasn't updated"
                            );
                        }
                    }
                    PeerToPeerMessageKind::AccountChainWitnessSignature(witness_signature) => {
                        tracing::info!("witness {peer} sent their signature");
                        let public_key: U256 =
                            keypair.signing_key.verifying_key().as_bytes().into();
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
                            timestamp: Default::default(),
                        };
                        let add_result = add_self_account_row(swarm, net, blockchain, account_row);
                        if let Err(e) = add_result {
                            tracing::error!("error adding self account row: {e}");
                        } else {
                            tracing::info!("added self account row");
                        }
                    }
                    PeerToPeerMessageKind::SignedTrx(trx) => {
                        tracing::debug!("signed trx received: {trx:?}");
                        let blockchain = blockchain.lock().await;
                        let account_chain = blockchain.get_account_chain();
                        let identity: PublicKey = keypair.u256_pubkey();
                        let peer_trx_chain = blockchain.get_ledger().get_transactions(identity);
                        if let Err(e) = trx.verify(account_chain, peer_trx_chain.as_ref()) {
                            tracing::info!(
                            "peer {sender_pubkey} (as signer) gave faulty trx {trx:?}, error: {e}"
                        );
                            return;
                        }
                        todo!()
                    }
                    PeerToPeerMessageKind::SignedMultiTrx(multi_transaction) => {
                        tracing::debug!("signed multi_transaction received: {multi_transaction:?}");
                        let blockchain = blockchain.lock().await;
                        let account_chain = blockchain.get_account_chain();
                        let identity: PublicKey = keypair.u256_pubkey();
                        let peer_trx_chain = blockchain.get_ledger().get_transactions(identity);
                        if let Err(e) =
                            multi_transaction.verify(account_chain, peer_trx_chain.as_ref())
                        {
                            tracing::info!(
                            "peer {sender_pubkey} (as signer) gave faulty multi_transaction {multi_transaction:?} with error: {e}"
                        );
                            return;
                        }
                        if let Err(e) = trx_pool.send(multi_transaction).await {
                            tracing::error!("error sending trx to trx_pool: {e}");
                            return;
                        }
                        tracing::debug!("sent trx to trx_pool");
                    }
                    _ => tracing::info!("ignoring response {message:?}"),
                },
            }
        }
    };
}
