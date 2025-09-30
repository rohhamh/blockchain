use libcore::{
    crypto::keypair::Keypair,
    primitives::{
        Blockchain, PeerToPeerMessage, PeerToPeerMessageKind, PublishMessage, PublishMessageKind,
    },
};
use libp2p::PeerId;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::network::p2p::Swarm;

pub async fn handle_publish_message(
    swarm: &mut Swarm,
    blockchain: Arc<Mutex<Blockchain>>,
    PublishMessage {
        sender_pubkey: peer_pubkey,
        message,
    }: PublishMessage,
    _keypair: &mut Keypair,
    peer_id: PeerId,
) {
    match message {
        PublishMessageKind::Transaction(trx) => {
            let mut bc = blockchain.lock().await;
            let account_chain = bc.get_account_chain();
            let sender_chain = bc.get_ledger().get_transactions(peer_pubkey);
            if let Err(e) = trx.verify(account_chain, sender_chain.as_ref()) {
                tracing::debug!("faulty transaction from peer {peer_id}: {e}");
                return;
            }
            let ledger = bc.get_ledger_mut();
            if let Err(e) = ledger.add_transactions(trx) {
                tracing::error!("error adding transaction to ledger: {e}");
            } else {
                tracing::debug!("pushed transaction to ledger");
            }
        }
        PublishMessageKind::GetAccountChainSize => {
            let blockchain = blockchain.clone().lock_owned().await;
            let account_table_len = blockchain.get_account_chain().accounts().len();
            if let Ok(len) = TryInto::<u128>::try_into(account_table_len) {
                swarm.behaviour_mut().request_response.send_request(
                    &peer_id,
                    PeerToPeerMessage {
                        sender_pubkey: peer_pubkey,
                        message: PeerToPeerMessageKind::AccountChainSize(len.into()),
                    },
                );
            }
        }
        PublishMessageKind::AskForAccountChain => {
            tracing::info!("{peer_id}: AskForAccountChain");
            let blockchain = blockchain.clone().lock_owned().await;
            let account_table = blockchain.get_account_chain();
            swarm.behaviour_mut().request_response.send_request(
                &peer_id,
                PeerToPeerMessage {
                    sender_pubkey: peer_pubkey,
                    message: PeerToPeerMessageKind::AccountChain(account_table.accounts().clone()),
                },
            );
        }
        PublishMessageKind::AccountRow(account_row) => {
            tracing::info!("new account row from {peer_id}");
            let mut blockchain = blockchain.lock().await;
            let has_transaction = blockchain
                .get_ledger()
                .contains_account(account_row.public_key);
            if !has_transaction {
                tracing::debug!(
                    "account row rejected due to having no transactions, public key: {}",
                    account_row.public_key
                );
                return;
            }
            let account_table = blockchain.get_account_chain_mut();
            let has_key = match account_table.has(&account_row.public_key) {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!(
                        "error checking whether account_table contains public key: {e}"
                    );
                    return;
                }
            };
            if !has_key {
                tracing::info!(
                    "updating account_table with group {} and group member {}",
                    account_row.group,
                    account_row.id_in_group
                );
                let _ = account_table.add(account_row);
            }
        }
        PublishMessageKind::MultiTransaction(mtrx) => {
            let mut bc = blockchain.lock().await;
            let account_chain = bc.get_account_chain();
            let sender_chain = bc.get_ledger().get_transactions(peer_pubkey);
            if let Err(e) = mtrx.verify(account_chain, sender_chain.as_ref()) {
                tracing::debug!("faulty multi transaction from peer {peer_id}: {e}");
                return;
            }
            let ledger = bc.get_ledger_mut();
            if let Err(e) = ledger.add_from_multi_transaction(mtrx) {
                tracing::error!("error adding frorm multi transaction to ledger: {e}");
            } else {
                tracing::debug!("pushed transaction to ledger");
            }
        }
        PublishMessageKind::GetLedgerSize => {
            tracing::debug!("got asked about our ledger size");
            let blockchain = blockchain.lock().await;
            let ledger = match blockchain.get_ledger().get_all_identities() {
                Ok(ids) => ids,
                Err(err) => {
                    tracing::error!("error getting ledger: {err}");
                    return;
                }
            };
            if let Ok(len) = TryInto::<u128>::try_into(ledger.len()) {
                // FIXME: this is bad logic as everyone who gets asked this, will try to connect to
                // the peer and tell them
                swarm.behaviour_mut().request_response.send_request(
                    &peer_id,
                    PeerToPeerMessage {
                        sender_pubkey: peer_pubkey,
                        message: PeerToPeerMessageKind::LedgerSize(len.into()),
                    },
                );
                tracing::debug!("responded our ledger size with {len}");
            }
        }
        PublishMessageKind::AskForLedger => {
            tracing::info!("{peer_id}: AskForLedger");
            let blockchain = blockchain.lock().await;
            let ledger = match blockchain.get_ledger().get_ledger_copy() {
                Ok(v) => v,
                Err(err) => {
                    tracing::error!("error getting ledger copy: {err}");
                    return
                },
            };
            swarm.behaviour_mut().request_response.send_request(
                &peer_id,
                PeerToPeerMessage {
                    sender_pubkey: peer_pubkey,
                    message: PeerToPeerMessageKind::Ledger(ledger),
                },
            );
        }
    }
}
