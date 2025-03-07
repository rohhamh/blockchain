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
            bc.get_ledger_mut().push_transaction(tx.sender.unwrap(), tx);
        }
        PublishMessageKind::Block(block) => {
            let blockchain = &mut blockchain.lock().await;
            let is_valid = block.verify_hash();
            tracing::info!(
                "got block with hash {:?}, valid = {is_valid}",
                block.header.hash.clone()
            );
            if !is_valid {
                tracing::info!("got invalid block: {:?}", block.header.hash);
            }
            // TODO: A few cases can happen here,
            // 1.  Node receives a new block whose parent isn't available, in this case
            //     node should probably inquire from other nodes about the latest state
            //     of the blockchain.
            // 2.  Node receives a new block whose prev is available.
            // 2.1 prev is the top block which means it should be pushed to the chain.
            // 2.2 prev isn't the top block, in this case the timestamp should be
            //     checked, if it had been mined earlier than the block available, then
            //     it should be replaced, however an old block shouldn't be replaced,
            //     like when a block from several hours ago is published
            //     block.header.timestamp seems very wrong here, probably the time of event arrival
            //     should be measured when two blocks arrive around the same time.
            if blockchain
                .get_block_by_hash(&block.header.parent_hash)
                .is_none()
            {
                todo!("handle received blocks whose prev isn't available, should probably keep them as pending blocks upto some point in time in case the node isn't up to date with the global blockchain state")
            } else {
                let latest_block = blockchain.get_latest_block();
                if latest_block.header.parent_hash == block.header.parent_hash {
                    if block.header.timestamp < latest_block.header.timestamp {
                        let _ = blockchain.replace_trailing_blocks(&latest_block, vec![block]);
                    }
                    return;
                }
                if let Err(err) = blockchain.push_block(block.clone()) {
                    tracing::info!("blockchain push_block error: {}", err);
                }
            };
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
