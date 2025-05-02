use std::sync::Arc;

use anyhow::bail;
use libcore::{
    crypto::keypair::Keypair,
    primitives::{
        self, AccountRow, Blockchain, PeerToPeerMessage, PeerToPeerMessageKind, TrxChain,
    },
};
use tokio::sync::Mutex;

use crate::{
    api::{Command, Data},
    network::p2p::Swarm,
};

pub async fn handle_command(
    swarm: &mut Swarm,
    _net: String,
    blockchain: &mut Arc<Mutex<Blockchain>>,
    keypair: &mut Keypair,
    message: Data,
) {
    let result = async {
        match message.command {
            Command::MakeTransaction(api_trx) => {
                if api_trx.recipient.len() != 32 {
                    bail!("invalid recipient address");
                }

                let mut tx = primitives::Transaction::new_with_tx_data(api_trx.into());
                tx.sign_and_set_sender(keypair)?;
                tx.hash()?;

                let bc = blockchain.lock().await;
                let pubkey = keypair.signing_key.verifying_key().as_bytes().into();
                let ledger = bc.get_ledger();
                let our_chain = ledger.get_transactions(pubkey);
                tx.verify_before_sign(our_chain)?;
                let witnesses = get_next_transaction_witnesses(our_chain);
                witnesses.iter().for_each(|witness: &&AccountRow| {
                    swarm.behaviour_mut().request_response.send_request(
                        &witness.as_libp2p_peer_id(),
                        PeerToPeerMessage {
                            sender_pubkey: keypair.u256_pubkey(),
                            message: PeerToPeerMessageKind::TrxForSignature(tx.clone()),
                        },
                    );
                });
                todo!("add tx to pool");
            }
        }
    }
    .await;
    let _ = message.rsp.send(result);
}

fn get_next_transaction_witnesses(_trx_chain: Option<&TrxChain>) -> Vec<&AccountRow> {
    todo!()
}
