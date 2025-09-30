use libcore::{
    crypto::keypair::Keypair,
    encode::serialize,
    primitives::{
        AccountChain, Blockchain, MultiTransaction, PeerToPeerMessage, PeerToPeerMessageKind,
        PublicKey, PublishMessage, PublishMessageKind,
    },
};
use libp2p::request_response;
use primitive_types::U512;
use std::sync::Arc;
use tokio::sync::{mpsc::Sender, Mutex};

use crate::{common::can_be_added_to_account_chain, network::p2p::Swarm};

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
                } => {
                    match message {
                        PeerToPeerMessageKind::Ok => {
                            _ = swarm.behaviour_mut().request_response.send_response(
                                channel,
                                PeerToPeerMessage {
                                    sender_pubkey: keypair.u256_pubkey(),
                                    message: PeerToPeerMessageKind::Ok,
                                },
                            );
                        }
                        PeerToPeerMessageKind::AccountChainSize(peer_account_chain_len) => {
                            let blockchain = blockchain.clone().lock_owned().await;
                            let account_chain_len = blockchain.get_account_chain().accounts().len();
                            tracing::info!("peer {peer} sent their account chain len: {peer_account_chain_len}, ours is {account_chain_len}");
                            if <usize as Into<U512>>::into(account_chain_len)
                                < peer_account_chain_len
                            {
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
                            let account_chain = blockchain.get_account_chain_mut();
                            _ = swarm.behaviour_mut().request_response.send_response(
                                channel,
                                PeerToPeerMessage {
                                    sender_pubkey: keypair.u256_pubkey(),
                                    message: PeerToPeerMessageKind::AccountChain(
                                        account_chain.accounts().clone(),
                                    ),
                                },
                            );
                            tracing::info!("sent our AccountChain to {peer}");
                        }
                        PeerToPeerMessageKind::AccountChain(their_account_chain_rows) => {
                            tracing::info!("{peer} sent their AccountChain");
                            let mut blockchain = blockchain.lock().await;
                            let our_len = blockchain.get_account_chain().accounts().len();
                            if our_len < their_account_chain_rows.len() {
                                blockchain
                                    .add_account_chain(AccountChain::new(their_account_chain_rows))
                                    .unwrap();
                                tracing::info!("AccountChain updated to that of peer {peer}");
                            } else {
                                tracing::info!(
                                    "{peer} sent their account chain but ours wasn't updated"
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
                        PeerToPeerMessageKind::AccountRowForSignature(mut row) => {
                            // TODO: Probably should take verification info to return a signature
                            tracing::debug!("{peer} asked for signature on account");
                            let blockchain = blockchain.lock().await;
                            if let Err(err) = can_be_added_to_account_chain(
                                peer_pubkey,
                                blockchain.get_ledger(),
                                blockchain.get_account_chain(),
                            ) {
                                tracing::debug!(
                                    "peer can't be added to the chain, rejecting... {err}"
                                );
                                let result = swarm.behaviour_mut().request_response.send_response(
                                    channel,
                                    PeerToPeerMessage {
                                        sender_pubkey: keypair.u256_pubkey(),
                                        message: PeerToPeerMessageKind::Reject(err.to_string()),
                                    },
                                );
                                let _ = result.map_err(|_| {
                                    tracing::error!(
                                        "error rejecting {peer}'s account_chain signature request"
                                    );
                                });
                                return;
                            }
                            tracing::debug!(
                                "peer can be added to the chain, going to sign as witness now"
                            );
                            row.sign_as_witness(keypair.signing_key.clone());
                            let result = swarm.behaviour_mut().request_response.send_response(
                                channel,
                                PeerToPeerMessage {
                                    sender_pubkey: keypair.u256_pubkey(),
                                    message: PeerToPeerMessageKind::SignedAccountRow(row),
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
                            let Ok(_signature) = trx.sign_as_witness(&mut keypair.signing_key)
                            else {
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
                        PeerToPeerMessageKind::SignedAccountRow(_row) => {}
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
                                tracing::debug!(
                                    "transaction verification failed for multi transaction: {err}"
                                );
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
                                tracing::debug!(
                                    "multi transaction verification failed for multi transaction: {e}"
                                );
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
                                    message: PeerToPeerMessageKind::SignedMultiTrx(
                                        signed_multi_trxs,
                                    ),
                                },
                            );
                        }
                        PeerToPeerMessageKind::SignedMultiTrx(_multi_transaction) => {
                            unreachable!("expected signed trx to always as response")
                        }
                        PeerToPeerMessageKind::Ledger(ledger) => {
                            tracing::info!("{peer} sent their Ledger");
                            let mut blockchain = blockchain.lock().await;
                            let our_len =
                                blockchain.get_ledger().get_all_identities().unwrap().len();
                            if our_len < ledger.get_all_identities().unwrap().len() {
                                blockchain.add_ledger(ledger).unwrap();
                                tracing::info!("ledger updated according to peer {peer}");
                            } else {
                                tracing::info!("{peer} sent their ledger but ours wasn't updated");
                            }
                        }
                        PeerToPeerMessageKind::LedgerSize(peer_ledger_len) => {
                            let blockchain = blockchain.lock().await;
                            // FIXME: This is bad check as a specific account's chain might have
                            // without any new identities being added to the chain
                            let ledger_len =
                                blockchain.get_ledger().get_all_identities().unwrap().len();
                            tracing::info!("peer {peer} sent their ledger len: {peer_ledger_len}, ours is {ledger_len}");
                            if <usize as Into<U512>>::into(ledger_len) < peer_ledger_len {
                                swarm.behaviour_mut().request_response.send_request(
                                    &peer,
                                    PeerToPeerMessage {
                                        sender_pubkey: keypair.u256_pubkey(),
                                        message: PeerToPeerMessageKind::AskForLedger,
                                    },
                                );
                                tracing::info!("asked for AccountChain from {peer}");
                            }
                        }
                        PeerToPeerMessageKind::AskForLedger => {
                            tracing::info!("{peer} is asking for Ledger");
                            let blockchain = blockchain.lock().await;
                            let ledger = blockchain.get_ledger().get_ledger_copy();
                            _ = swarm.behaviour_mut().request_response.send_response(
                                channel,
                                PeerToPeerMessage {
                                    sender_pubkey: keypair.u256_pubkey(),
                                    message: PeerToPeerMessageKind::Ledger(ledger.unwrap()),
                                },
                            );
                            tracing::info!("sent our AccountChain to {peer}");
                        }
                    }
                }
                request_response::Message::Response {
                    request_id: _,
                    response:
                        PeerToPeerMessage {
                            sender_pubkey,
                            message,
                        },
                } => match message {
                    PeerToPeerMessageKind::AccountChain(their_account_chain) => {
                        tracing::info!("{peer} sent their AccountChain");
                        let mut blockchain = blockchain.lock().await;
                        let our_len = blockchain.get_account_chain().accounts().len();
                        if our_len < their_account_chain.len() {
                            blockchain
                                .add_account_chain(AccountChain::new(their_account_chain))
                                .unwrap();
                            tracing::info!("AccountChain updated according to peer {peer}");
                        } else {
                            tracing::info!(
                                "{peer} sent their account chain but ours wasn't updated"
                            );
                        }
                    }
                    PeerToPeerMessageKind::SignedAccountRow(row) => {
                        tracing::info!("witness {peer} signed our account row");
                        if let Err(err) = row.verify_witness_signature() {
                            tracing::error!("bad signature for account row from witness: {err}");
                            return;
                        }
                        // NOTE: What if group changes by the time signature arrives?
                        // TODO: Shouldn't peer_id of this message suffice for getting witness' id?

                        let msg = PublishMessage {
                            sender_pubkey,
                            message: PublishMessageKind::AccountRow(row.clone()),
                        };
                        let serialized_msg = match serialize(&msg) {
                            Ok(v) => v,
                            Err(err) => {
                                tracing::error!(
                                    "error serializing signed account row for publish: {err}"
                                );
                                return;
                            }
                        };
                        let publish_result = swarm.publish(net, &serialized_msg);
                        match publish_result {
                            Ok(id) => {
                                tracing::info!("signed accuont row published, id: {id}")
                            }
                            Err(err) => {
                                tracing::error!("error publishing signed account row: {err}");
                                return;
                            }
                        }
                        if let Err(err) = blockchain
                            .lock_owned()
                            .await
                            .get_account_chain_mut()
                            .add(row)
                        {
                            tracing::error!(
                                "error adding signed account row to account_chain: {err}"
                            );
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
                        let our_trx_chain = blockchain.get_ledger().get_transactions(identity);
                        if let Err(e) =
                            multi_transaction.verify(account_chain, our_trx_chain.as_ref())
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
                    PeerToPeerMessageKind::Ledger(ledger) => {
                        tracing::info!("{peer} sent their Ledger");
                        let mut blockchain = blockchain.lock().await;
                        let our_len = blockchain.get_ledger().get_all_identities().unwrap().len();
                        if our_len < ledger.get_all_identities().unwrap().len() {
                            blockchain.add_ledger(ledger).unwrap();
                            tracing::info!("ledger updated according to peer {peer}");
                        } else {
                            tracing::info!("{peer} sent their ledger but ours wasn't updated");
                        }
                    }
                    _ => tracing::info!("ignoring response {message:?}"),
                },
            }
        }
    };
}
