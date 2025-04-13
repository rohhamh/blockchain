use libcore::{
    crypto::keypair::Keypair,
    primitives::{
        Blockchain, PeerToPeerMessage, PeerToPeerMessageKind, PublicKey, PublishMessage,
        PublishMessageKind,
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
    keypair: &mut Keypair,
    peer_id: PeerId,
) {
    match message {
        PublishMessageKind::Transaction(tx) => {
            let mut bc = blockchain.lock().await;
            let account_chain = bc.get_account_chain();
            let identity: PublicKey = keypair.signing_key.verifying_key().as_bytes().into();
            let self_row = account_chain.get_account_row(&identity).unwrap();
            let sender_chain = bc.get_ledger().get_transactions(peer_pubkey);
            if let Err(e) = tx.verify(
                sender_chain,
                account_chain.get_witness_row(self_row.group).unwrap(),
            ) {
                tracing::debug!("faulty transaction from peer {peer_id}: {e}");
                return;
            }
            let ledger = bc.get_ledger_mut();
            ledger.push_transaction(tx.sender.unwrap(), tx.clone());

            // TODO: add to receiver chain too
            ledger.push_transaction(identity, tx);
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
            let account_table = blockchain.get_account_chain_mut();
            if !account_table.has(&account_row.public_key) {
                tracing::info!(
                    "updating account_table with group {} and group member {}",
                    account_row.group,
                    account_row.id_in_group
                );
                let _ = account_table.add(account_row);
            }
        }
    }
}
