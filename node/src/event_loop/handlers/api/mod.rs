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
