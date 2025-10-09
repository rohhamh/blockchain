use std::sync::Arc;

use anyhow::bail;
use libcore::{
    crypto::keypair::Keypair,
    primitives::{
        self, AccountRow, Blockchain, MultiTransaction, PeerToPeerMessage, PeerToPeerMessageKind,
    },
};
use tokio::sync::{mpsc::Sender, Mutex};

use crate::{
    api::{Command, Data},
    common::{add_self_to_account_chain, get_trx_chain_next_witnesses},
    network::p2p::Swarm,
};

pub async fn handle_command(
    swarm: &mut Swarm,
    _net: String,
    blockchain: &mut Arc<Mutex<Blockchain>>,
    keypair: &mut Keypair,
    trx_pool: Sender<MultiTransaction>,
    message: Data,
) {
    let result = async {
        match message.command {
            Command::MakeTransaction(api_trx) => {
                if api_trx.recipient.len() != 32 {
                    bail!("invalid recipient address");
                }

                let mut trx = primitives::Transaction::new_with_tx_data(api_trx.into());

                let bc = blockchain.lock().await;
                let pubkey = keypair.signing_key.verifying_key().as_bytes().into();
                let ledger = bc.get_ledger();
                let account_chain = bc.get_account_chain();

                if !account_chain.has(&pubkey)? {
                    add_self_to_account_chain(swarm, bc).map_err(|e| {
                        anyhow::format_err!(
                            "error trying to add this account to the blockchain: {e}"
                        )
                    })?;
                    bail!("this account is not added to the blockchain yet, try again later")
                }

                let Some(our_chain) = ledger.get_transactions(pubkey) else {
                    bail!("expected our chain to exist when making transaction")
                };

                trx.set_prev(&our_chain);
                trx.sign_and_set_sender(&mut keypair.signing_key)?;
                trx.hash()?;

                trx.witness_verify_before_sign(Some(&our_chain))?;

                let witnesses = get_trx_chain_next_witnesses(
                    bc.get_account_chain(),
                    &our_chain,
                    keypair.u256_pubkey(),
                )?;
                let witness_addrs = witnesses.iter().map(|w| w.public_key).collect::<Vec<_>>();
                let mtrx = trx.into_trx_with_fee_and_rewards(keypair, &witness_addrs)?;
                if let Err(e) = trx_pool.send(mtrx.clone()).await {
                    tracing::error!("error send trx_pool: {e}");
                    bail!(e)
                }
                witnesses.iter().for_each(|witness: &AccountRow| {
                    tracing::debug!(
                        "peer {} was chosen as witness for this transaction",
                        serde_json::to_string(&witness.public_key).unwrap()
                    );
                    let id = swarm.behaviour_mut().request_response.send_request(
                        &witness.as_libp2p_peer_id(),
                        PeerToPeerMessage {
                            sender_pubkey: keypair.u256_pubkey(),
                            message: PeerToPeerMessageKind::MultiTrxForSignature(mtrx.clone()),
                        },
                    );
                    tracing::debug!(
                        "peer {} was sent the mtrx, outbound request id: {id}",
                        witness.as_libp2p_peer_id()
                    );
                });
                tracing::trace!("mtrx: {mtrx:?}");
                Ok(())
            }
        }
    }
    .await;
    let _ = message.rsp.send(result);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::types::{Command, Data, Transaction as ApiTransaction},
        network::p2p::SwarmConfig,
    };
    use libcore::{
        crypto::keypair,
        primitives::{
            transaction::{self, Kind, PrevTrx, Transactions, TrxData},
            Timestamp,
        },
    };
    use libp2p::futures::channel::oneshot;

    // Helper to set up the environment for tests
    async fn setup_test_env() -> (Swarm, Arc<Mutex<Blockchain>>, Keypair) {
        let keypair = keypair::generate_keypair();
        let swarm_config = SwarmConfig {
            topic: "test",
            identity: keypair.clone(),
            mdns: false,
            kad: false,
            bootnodes: vec![],
        };
        let swarm = Swarm::new(swarm_config).unwrap();

        let mut blockchain = Blockchain::new();

        // Add our own account to the chains
        let our_pubkey = keypair.u256_pubkey();
        let account_chain = blockchain.get_account_chain_mut();
        let our_account_row = account_chain.new_row(our_pubkey).unwrap().unwrap();
        account_chain.add(our_account_row).unwrap();

        // Add a witness account to the chain
        let witness_keypair = keypair::generate_keypair();
        let witness_pubkey = witness_keypair.u256_pubkey();
        let witness_account_row = account_chain.new_row(witness_pubkey).unwrap().unwrap();
        account_chain.add(witness_account_row).unwrap();

        // Give our account an initial balance via a reward transaction
        let ledger = blockchain.get_ledger_mut();
        let mut initial_funding = transaction::Transaction::new_with_tx_data(TrxData {
            version: transaction::Version::One,
            nonce: 0,
            amount: -1_000_000, // Negative amount for a credit/reward
            recipient: our_pubkey,
            prev_trx: None,
            timestamp: Timestamp(0),
            data: None,
        });
        initial_funding.kind = Kind::Reward;
        initial_funding.hash().unwrap();

        ledger
            .push_transaction(our_pubkey, initial_funding)
            .unwrap();

        let blockchain = Arc::new(Mutex::new(blockchain));

        (swarm, blockchain, keypair)
    }

    #[tokio::test]
    async fn test_handle_command_make_transaction_success() {
        let (mut swarm, mut blockchain, mut keypair) = setup_test_env().await;
        let (trx_pool_tx, mut trx_pool_rx) = tokio::sync::mpsc::channel(32);

        // Calculate the expected hash based on the logic in `set_prev`
        let expected_prev_hash = {
            let bc = blockchain.lock().await;
            let our_chain = bc
                .get_ledger()
                .get_transactions(keypair.u256_pubkey())
                .unwrap();
            // `set_prev` hashes incoming transactions. Our reward is an incoming trx.
            let incoming_trxs = our_chain
                .get_unverified_incoming_trxs(None)
                .unwrap()
                .unwrap();
            let mut trxs = Transactions(incoming_trxs);
            trxs.0.sort_by_key(|t| t.inner.timestamp.0);
            trxs.hash().as_slice().into()
        };

        let (rsp_tx, rsp_rx) = oneshot::channel();
        let recipient_keypair = keypair::generate_keypair();

        let api_trx = ApiTransaction {
            recipient: recipient_keypair
                .signing_key
                .verifying_key()
                .to_bytes()
                .to_vec(),
            amount: 10,
            data: None,
        };

        let message = Data {
            command: Command::MakeTransaction(api_trx),
            rsp: rsp_tx,
        };

        handle_command(
            &mut swarm,
            "testnet".to_string(),
            &mut blockchain,
            &mut keypair,
            trx_pool_tx,
            message,
        )
        .await;

        // Check the response from the handler
        let response = rsp_rx.await.unwrap();
        assert!(
            response.is_ok(),
            "Handler returned an error: {:?}",
            response.unwrap_err()
        );

        // Check that a MultiTransaction was sent to the transaction pool
        let mtrx = trx_pool_rx.recv().await;
        assert!(mtrx.is_some(), "No transaction was sent to the pool");
        let mtrx = mtrx.unwrap();

        // Verify the MultiTransaction contents
        assert_eq!(mtrx.trxs.len(), 3); // Should contain main, fee, and reward transactions

        // 1. Check the main transaction
        let main_trx = mtrx
            .trxs
            .iter()
            .find(|t| t.kind == Kind::Payment)
            .expect("No payment transaction found");

        // 2. Verify that the transaction was correctly modified
        assert!(main_trx.hash.is_some(), "Transaction was not hashed");
        assert!(main_trx.signature.is_some(), "Transaction was not signed");
        assert_eq!(
            main_trx.sender,
            Some(keypair.u256_pubkey()),
            "Sender was not set correctly"
        );
        assert_eq!(
            main_trx.inner.prev_trx,
            Some(PrevTrx(expected_prev_hash)),
            "prev_trx was not set correctly"
        );

        // 3. Check the transaction data
        assert_eq!(main_trx.inner.amount, 10);
        assert_eq!(main_trx.inner.recipient, recipient_keypair.u256_pubkey());

        // 4. Check for the fee transaction
        assert!(
            mtrx.trxs.iter().any(|t| t.kind == Kind::Fee),
            "No fee transaction found"
        );

        // 5. Check for the reward transaction
        assert!(
            mtrx.trxs.iter().any(|t| t.kind == Kind::Reward),
            "No reward transaction found"
        );
    }

    #[tokio::test]
    async fn test_handle_command_account_not_in_chain() {
        // 1. Arrange
        let mut keypair = keypair::generate_keypair();
        let swarm_config = SwarmConfig {
            topic: "test",
            identity: keypair.clone(),
            mdns: false,
            kad: false,
            bootnodes: vec![],
        };
        let mut swarm = Swarm::new(swarm_config).unwrap();

        // Set up a blockchain where the account has transactions but is not in the account chain
        let mut blockchain = Blockchain::new();
        let our_pubkey = keypair.u256_pubkey();
        let ledger = blockchain.get_ledger_mut();
        let mut initial_funding = transaction::Transaction::new_with_tx_data(TrxData {
            version: transaction::Version::One,
            nonce: 0,
            amount: -1_000_000,
            recipient: our_pubkey,
            prev_trx: None,
            timestamp: Timestamp(0),
            data: None,
        });
        initial_funding.kind = Kind::Reward;
        initial_funding.hash().unwrap();
        ledger
            .push_transaction(our_pubkey, initial_funding)
            .unwrap();
        let mut blockchain = Arc::new(Mutex::new(blockchain));

        let (trx_pool_tx, _trx_pool_rx) = tokio::sync::mpsc::channel(32);
        let (rsp_tx, rsp_rx) = oneshot::channel();
        let recipient_keypair = keypair::generate_keypair();

        let api_trx = ApiTransaction {
            recipient: recipient_keypair
                .signing_key
                .verifying_key()
                .to_bytes()
                .to_vec(),
            amount: 10,
            data: None,
        };

        let message = Data {
            command: Command::MakeTransaction(api_trx),
            rsp: rsp_tx,
        };

        // 2. Act
        handle_command(
            &mut swarm,
            "testnet".to_string(),
            &mut blockchain,
            &mut keypair,
            trx_pool_tx,
            message,
        )
        .await;

        // 3. Assert
        let response = rsp_rx.await.unwrap();
        assert!(response.is_err());
        let err = response.unwrap_err();
        // The inner error comes from `get_account_chain_next_witnesses`
        assert_eq!(
            err.to_string(),
            "error trying to add this account to the blockchain: empty account chain"
        );
    }

    #[tokio::test]
    async fn test_handle_command_invalid_recipient() {
        // 1. Arrange
        let (mut swarm, mut blockchain, mut keypair) = setup_test_env().await;
        let (trx_pool_tx, _trx_pool_rx) = tokio::sync::mpsc::channel(32);
        let (rsp_tx, rsp_rx) = oneshot::channel();

        // An invalid recipient address (e.g., just a few bytes)
        let api_trx = ApiTransaction {
            recipient: vec![1, 2, 3],
            amount: 10,
            data: None,
        };

        let message = Data {
            command: Command::MakeTransaction(api_trx),
            rsp: rsp_tx,
        };

        // 2. Act
        handle_command(
            &mut swarm,
            "testnet".to_string(),
            &mut blockchain,
            &mut keypair,
            trx_pool_tx,
            message,
        )
        .await;

        // 3. Assert
        let response = rsp_rx.await.unwrap();
        assert!(response.is_err());
        let err = response.unwrap_err();
        assert_eq!(err.to_string(), "invalid recipient address");
    }

    #[tokio::test]
    async fn test_handle_command_no_previous_transactions() {
        // 1. Arrange
        // Set up a blockchain where the account is in the chain but has no transactions
        let mut keypair = keypair::generate_keypair();
        let swarm_config = SwarmConfig {
            topic: "test",
            identity: keypair.clone(),
            mdns: false,
            kad: false,
            bootnodes: vec![],
        };
        let mut swarm = Swarm::new(swarm_config).unwrap();
        let mut blockchain = Blockchain::new();
        let our_pubkey = keypair.u256_pubkey();
        let account_chain = blockchain.get_account_chain_mut();
        let our_account_row = account_chain.new_row(our_pubkey).unwrap().unwrap();
        account_chain.add(our_account_row).unwrap();
        let mut blockchain = Arc::new(Mutex::new(blockchain));

        let (trx_pool_tx, _trx_pool_rx) = tokio::sync::mpsc::channel(32);
        let (rsp_tx, rsp_rx) = oneshot::channel();
        let recipient_keypair = keypair::generate_keypair();

        let api_trx = ApiTransaction {
            recipient: recipient_keypair
                .signing_key
                .verifying_key()
                .to_bytes()
                .to_vec(),
            amount: 10,
            data: None,
        };

        let message = Data {
            command: Command::MakeTransaction(api_trx),
            rsp: rsp_tx,
        };

        // 2. Act
        handle_command(
            &mut swarm,
            "testnet".to_string(),
            &mut blockchain,
            &mut keypair,
            trx_pool_tx,
            message,
        )
        .await;

        // 3. Assert
        let response = rsp_rx.await.unwrap();
        assert!(response.is_err());
        let err = response.unwrap_err();
        assert_eq!(
            err.to_string(),
            "expected our chain to exist when making transaction"
        );
    }

    #[tokio::test]
    async fn test_handle_command_not_enough_witnesses() {
        // 1. Arrange
        // Set up a blockchain where our account is the only one in the account chain
        let mut keypair = keypair::generate_keypair();
        let swarm_config = SwarmConfig {
            topic: "test",
            identity: keypair.clone(),
            mdns: false,
            kad: false,
            bootnodes: vec![],
        };
        let mut swarm = Swarm::new(swarm_config).unwrap();
        let mut blockchain = Blockchain::new();
        let our_pubkey = keypair.u256_pubkey();

        // Add our account to the account chain
        let account_chain = blockchain.get_account_chain_mut();
        let our_account_row = account_chain.new_row(our_pubkey).unwrap().unwrap();
        account_chain.add(our_account_row).unwrap();

        // Give our account a balance and transaction history
        let ledger = blockchain.get_ledger_mut();
        let mut initial_funding = transaction::Transaction::new_with_tx_data(TrxData {
            version: transaction::Version::One,
            nonce: 0,
            amount: -1_000_000,
            recipient: our_pubkey,
            prev_trx: None,
            timestamp: Timestamp(0),
            data: None,
        });
        initial_funding.kind = Kind::Reward;
        initial_funding.hash().unwrap();
        ledger
            .push_transaction(our_pubkey, initial_funding)
            .unwrap();
        let mut blockchain = Arc::new(Mutex::new(blockchain));

        let (trx_pool_tx, _trx_pool_rx) = tokio::sync::mpsc::channel(32);
        let (rsp_tx, rsp_rx) = oneshot::channel();
        let recipient_keypair = keypair::generate_keypair();

        let api_trx = ApiTransaction {
            recipient: recipient_keypair
                .signing_key
                .verifying_key()
                .to_bytes()
                .to_vec(),
            amount: 10,
            data: None,
        };

        let message = Data {
            command: Command::MakeTransaction(api_trx),
            rsp: rsp_tx,
        };

        // 2. Act
        handle_command(
            &mut swarm,
            "testnet".to_string(),
            &mut blockchain,
            &mut keypair,
            trx_pool_tx,
            message,
        )
        .await;

        // 3. Assert
        let response = rsp_rx.await.unwrap();
        assert!(response.is_err());
        let err = response.unwrap_err();
        assert_eq!(err.to_string(), "range empty after removing the sender");
    }
}
