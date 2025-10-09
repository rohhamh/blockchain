use libcore::{
    crypto::keypair::Keypair,
    primitives::{
        Blockchain, PeerToPeerMessage, PeerToPeerMessageKind, PublishMessage, PublishMessageKind,
    },
};
use libp2p::PeerId;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::network::p2p::SwarmApi;

pub async fn handle_publish_message<S: SwarmApi>(
    swarm: &mut S,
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
                swarm.send_request(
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
            swarm.send_request(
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
                swarm.send_request(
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
                    return;
                }
            };
            swarm.send_request(
                &peer_id,
                PeerToPeerMessage {
                    sender_pubkey: peer_pubkey,
                    message: PeerToPeerMessageKind::Ledger(ledger),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use libcore::{
        crypto::keypair,
        primitives::{
            transaction::{PrevTrx, Transaction, TrxData, Version},
            PublicKey, Timestamp,
        },
    };

    use primitive_types::U256;
    use sha3::{Digest, Sha3_256};

    // A mock swarm to spy on sent messages
    struct MockSwarm {
        // We can use a channel to check what messages were sent
        sent_messages: tokio::sync::mpsc::Sender<PeerToPeerMessage>,
    }

    impl SwarmApi for MockSwarm {
        fn send_request(&mut self, _peer_id: &PeerId, message: PeerToPeerMessage) {
            self.sent_messages.try_send(message).unwrap();
        }

        fn send_response(
            &mut self,
            _channel: libp2p::request_response::ResponseChannel<PeerToPeerMessage>,
            _message: PeerToPeerMessage,
        ) -> Result<(), PeerToPeerMessage> {
            unimplemented!();
        }

        fn publish(
            &mut self,
            _topic: &str,
            _data: &[u8],
        ) -> Result<libp2p::gossipsub::MessageId, libp2p::gossipsub::PublishError> {
            unimplemented!();
        }
    }

    // Helper to create a valid, signed transaction
    fn create_valid_transaction(
        keypair: &mut Keypair,
        recipient: PublicKey,
        prev_trx: Option<PrevTrx>,
    ) -> Transaction {
        let mut trx = Transaction::new_with_tx_data(TrxData {
            version: Version::One,
            nonce: 1,
            amount: 10,
            recipient,
            prev_trx,
            timestamp: Timestamp(2), // Use a later timestamp
            data: None,
        });
        trx.sign_and_set_sender(&mut keypair.signing_key).unwrap();
        trx.hash().unwrap();
        trx
    }

    #[tokio::test]
    async fn test_handle_transaction_valid() {
        // 1. Arrange
        let mut sender_keypair = keypair::generate_keypair();
        let recipient_keypair = keypair::generate_keypair();
        let mut blockchain = Blockchain::new();
        let sender_pubkey = sender_keypair.u256_pubkey();

        // Add sender to the account chain
        let account_chain = blockchain.get_account_chain_mut();
        let sender_account_row = account_chain.new_row(sender_pubkey).unwrap().unwrap();
        account_chain.add(sender_account_row).unwrap();

        // Give sender a balance and a transaction history
        let ledger = blockchain.get_ledger_mut();
        let mut funding_trx = Transaction::new_with_tx_data(TrxData {
            version: Version::One,
            nonce: 0,
            amount: -100,
            recipient: sender_pubkey,
            prev_trx: None,
            timestamp: Timestamp(1),
            data: None,
        });
        funding_trx.kind = libcore::primitives::transaction::Kind::Reward;
        funding_trx.hash().unwrap();
        ledger.push_transaction(sender_pubkey, funding_trx).unwrap();

        let blockchain = Arc::new(Mutex::new(blockchain));

        // Calculate the correct prev_hash, which is a hash of incoming transactions
        let expected_prev_hash = {
            let bc = blockchain.lock().await;
            let our_chain = bc.get_ledger().get_transactions(sender_pubkey).unwrap();
            let mut incoming_trxs = our_chain
                .get_unverified_incoming_trxs(None)
                .unwrap()
                .unwrap();
            incoming_trxs.sort_by_key(|t| t.inner.timestamp.0);

            let mut state = Sha3_256::new();
            for t in incoming_trxs.iter() {
                state.update(t.hash.clone().unwrap());
            }
            let hash_bytes = state.finalize();
            U256::from(hash_bytes.as_slice())
        };

        let (tx, _rx) = tokio::sync::mpsc::channel(32);
        let mut mock_swarm = MockSwarm { sent_messages: tx };
        let mut keypair_for_handler = keypair::generate_keypair(); // This keypair isn't used in this handler path

        let valid_trx = create_valid_transaction(
            &mut sender_keypair,
            recipient_keypair.u256_pubkey(),
            Some(PrevTrx(expected_prev_hash)),
        );

        let message = PublishMessage {
            sender_pubkey,
            message: PublishMessageKind::Transaction(valid_trx.clone()),
        };

        // 2. Act
        handle_publish_message(
            &mut mock_swarm,
            blockchain.clone(),
            message,
            &mut keypair_for_handler,
            PeerId::random(),
        )
        .await;

        // 3. Assert
        let bc = blockchain.lock().await;
        assert!(
            bc.get_ledger()
                .contains_account(recipient_keypair.u256_pubkey()),
            "Recipient account was not created"
        );
        let sender_chain = bc.get_ledger().get_transactions(sender_pubkey).unwrap();
        assert_eq!(sender_chain.get_chain().len(), 2); // Funding trx + new trx
        assert_eq!(
            sender_chain.get_last().unwrap().hash,
            valid_trx.hash,
            "The new transaction was not added to the sender chain"
        );
    }

    #[tokio::test]
    async fn test_handle_transaction_invalid() {
        // 1. Arrange
        let mut sender_keypair = keypair::generate_keypair();
        let recipient_keypair = keypair::generate_keypair();
        let blockchain = Blockchain::new();
        let blockchain = Arc::new(Mutex::new(blockchain));
        let (tx, _rx) = tokio::sync::mpsc::channel(32);
        let mut mock_swarm = MockSwarm { sent_messages: tx };
        let mut keypair_for_handler = keypair::generate_keypair();

        let mut invalid_trx =
            create_valid_transaction(&mut sender_keypair, recipient_keypair.u256_pubkey(), None);
        // Invalidate the signature by changing the amount
        invalid_trx.inner.amount = 999;

        let message = PublishMessage {
            sender_pubkey: sender_keypair.u256_pubkey(),
            message: PublishMessageKind::Transaction(invalid_trx.clone()),
        };

        // 2. Act
        handle_publish_message(
            &mut mock_swarm,
            blockchain.clone(),
            message,
            &mut keypair_for_handler,
            PeerId::random(),
        )
        .await;

        // 3. Assert
        let bc = blockchain.lock().await;
        assert!(!bc
            .get_ledger()
            .contains_account(sender_keypair.u256_pubkey()));
        assert!(!bc
            .get_ledger()
            .contains_account(recipient_keypair.u256_pubkey()));
    }
}
