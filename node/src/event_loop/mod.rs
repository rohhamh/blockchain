use std::{error::Error, sync::Arc};

use crate::{api, common::add_self_account_row, network::p2p::BehaviourEvent};
use libcore::{
    crypto::keypair::{Keypair, Signature},
    encode::{self, serialize},
    primitives::{self, AccountChain, AccountRow, Blockchain, PeerToPeerMessage, PublishMessage, Transaction},
};
use libp2p::{futures::StreamExt, mdns, request_response, swarm::SwarmEvent, PeerId};
use primitive_types::U256;
use serde::Serialize;
use tokio::{
    select,
    sync::{
        mpsc::{Receiver, Sender},
        Mutex,
    },
    task::JoinHandle,
};

use crate::network::p2p::Swarm;

pub mod handlers;

pub struct EventLoop<'a> {
    net: String,
    swarm: &'a mut Swarm,
    blockchain: Arc<Mutex<Blockchain>>,
    keypair: Keypair,
}

impl<'a> EventLoop<'a> {
    pub fn new(
        swarm: &'a mut Swarm,
        net: String,
        blockchain: Arc<Mutex<Blockchain>>,
        keypair: Keypair,
    ) -> EventLoop<'a> {
        Self {
            swarm,
            net,
            blockchain,
            keypair,
        }
    }

    pub async fn run(
        mut self,
        mut api_rx: Receiver<api::types::Data>,
        txpool_tx: Sender<primitives::Transaction>,
        mut http_server: JoinHandle<()>,
    ) -> Result<(), Box<dyn Error>> {
        loop {
            select! {
                event = self.swarm.select_next_some() => handlers::swarm::handle_event(self.swarm, &mut self.blockchain, event).await,
                msg = api_rx.recv() => if let Some(message) = msg {
                    let result: Result<(), Box<dyn Error + Send + Sync>> = match message.command {
                        api::Command::MakeTransaction(api_trx) => {
                            if api_trx.recipient.len() != 32 {
                                return Err("invalid recipient address".into())
                            }
                            let mut tx = primitives::Transaction::new(api_trx.into(), None, None, None);
                            if let Err(error) = tx.sign_and_set_sender(&mut self.keypair) {
                                return Err(Box::from(error.to_string()))
                            }
                            if let Err(error) = tx.hash() { return Err(Box::from(error.to_string())) }
                            let to_publish = match serialize(&PublishMessage::Transaction(tx.clone())) {
                                Ok(val) => val,
                                Err(err) => { return Err(err) },
                            };
                            let _ = txpool_tx.send(tx.clone()).await;
                            let mut blockchain = self.blockchain.lock().await;
                            let ledger = blockchain.get_ledger_mut();
                            let trxs = ledger.get_transactions(self.keypair.verifying_key.to_bytes().into());
                            let trx = primitives::Trx {
                                sender: tx.sender.unwrap(),
                                recipient: tx.inner.recipient,
                                amount: tx.inner.amount,
                                sender_signature: tx.signature.unwrap(),
                                // FIXME: get actual witness signature
                                witness_signature: tx.signature.unwrap(),
                                currency: "default".to_string()
                            };
                            trxs.push(trx);
                            match self.swarm.publish(&self.net, &to_publish) {
                                Ok(_) => Ok(()),
                                Err(err) => {
                                    tracing::info!("Unhandled publish error {}", err);
                                    Ok(())
                                },
                            }
                        },
                    };
                    let _ = message.rsp.send(result);
                },
                server_result = &mut http_server => {
                    match server_result {
                        Ok(_) => tracing::info!("Graceful exit of HTTP server"),
                        Err(e) => panic!("HTTP server panic {e:?}"),
                    }
                    break;
                },
            }
        }
        Ok(())
    }

    pub async fn initiate_node(&mut self) -> Result<(), Box<dyn Error>> {
        self.try_wait_for_peers().await.unwrap();
        // FIXME: If two nodes start at the same time, both would become witness of group 0
        if !self.swarm.connected_peers().collect::<Vec<_>>().is_empty() {
            tracing::debug!("found peers, asking for account table");
            self.get_live_account_table().await?;
        } else {
            tracing::info!("no peers found, adding self to account table");
            self.check_add_self_to_account_table().await?;
        }
        Ok(())
    }

    async fn get_witness_signature(&mut self, trx: &Transaction) -> Result<(), Box<dyn Error>> {
        let bytes = encode::serialize(trx)?;
        let mg = PeerToPeerMessage::AskForSignature(bytes);
        let mut bc = self.blockchain.lock().await;
        let mut account_chain = bc.get_account_chain_mut();
        self.swarm
            .behaviour_mut()
            .request_response
            .send_request(&self.get_witness_peer_id(&mut account_chain), mg);
        return Ok(());
    }

    async fn try_wait_for_peers(&mut self) -> Result<(), Box<dyn Error>> {
        let sleep = tokio::time::sleep(tokio::time::Duration::from_secs(5));
        tokio::pin!(sleep);
        tracing::info!("waiting for peers to be found");
        let mut added_peers = false;
        loop {
            select! {
                _ = &mut sleep => {
                    if added_peers {
                        tracing::info!("peers have been added, waiting for connection establishment");
                        sleep.as_mut().reset(tokio::time::Instant::now() + tokio::time::Duration::from_secs(2));
                        continue;
                    }
                    tracing::debug!("peer search over");
                    return Ok(())
                }
                event = self.swarm.select_next_some() => {
                    if let SwarmEvent::ConnectionEstablished {..} = &event {
                        added_peers = false;
                        tracing::debug!("connection established to added peer")
                    }
                    self.handle_discovered_events(event, &mut added_peers)
                },
            }
        }
    }

    fn handle_discovered_events(
        &mut self,
        event: SwarmEvent<BehaviourEvent>,
        added_peers: &mut bool,
    ) {
        if let SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns_event)) = event {
            match mdns_event {
                mdns::Event::Discovered(list) => {
                    tracing::debug!("list of discovered peers {list:?}");
                    for (peer_id, _multiaddr) in list {
                        self.swarm
                            .behaviour_mut()
                            .gossipsub
                            .add_explicit_peer(&peer_id);
                        *added_peers = true;
                    }
                }
                mdns::Event::Expired(list) => {
                    for (peer_id, _multiaddr) in list {
                        self.swarm
                            .behaviour_mut()
                            .gossipsub
                            .remove_explicit_peer(&peer_id);
                    }
                }
            }
        }
    }

    async fn get_live_account_table(&mut self) -> Result<(), Box<dyn Error>> {
        if let Err(err) = self.swarm.publish(
            &self.net,
            &serialize(&PublishMessage::GetAccountChainSize).unwrap(),
        ) {
            return Err(err.into());
        };
        let sleep = tokio::time::sleep(tokio::time::Duration::from_secs(10));
        tokio::pin!(sleep);
        tracing::debug!("asking peers for their account table");
        loop {
            select! {
                _ = &mut sleep => {
                    self.check_add_self_to_account_table().await?;
                    return Ok(())
                }
                event = self.swarm.select_next_some() => {
                    if let SwarmEvent::Behaviour(
                        BehaviourEvent::RequestResponse(
                            request_response::Event::Message { peer, message }
                        )
                    ) = event {
                        sleep.as_mut().reset(tokio::time::Instant::now() + tokio::time::Duration::from_secs(2));
                        handlers::swarm::request_response::handle_request_response_event(
                            self.swarm,
                            &self.net,
                            self.blockchain.clone(),
                            &mut self.keypair,
                            request_response::Event::Message{ peer, message }
                        ).await;
                    } else {
                        tracing::debug!("got irrelevant event {event:?}");
                    }
                }
            }
        }
    }

    async fn check_add_self_to_account_table(&mut self) -> Result<(), Box<dyn Error>> {
        // TODO: add own key to account table
        let mut blockchain = self.blockchain.clone().lock_owned().await;
        let account_table = blockchain.get_account_chain_mut();
        let public_key: U256 = self.keypair.verifying_key.as_bytes().into();

        if account_table.has(&public_key) {
            return Ok(());
        }

        let (group, group_id) = account_table.get_next_group_and_id();
        let mut public_key_u8 = [0; 32];
        public_key.to_big_endian(&mut public_key_u8);
        let tbs = [
            &group.to_be_bytes()[..],
            &group_id.to_be_bytes()[..],
            &public_key_u8[..],
        ]
        .concat();
        if group_id == 0 {
            tracing::info!("we are witness of group {group}");
            let witness_signature = self.keypair.signing_key.sign(&tbs);
            let account_row = AccountRow {
                group,
                id_in_group: group_id,
                public_key,
                foreign_platform_keys: vec![],
                witness_signature: witness_signature.to_bytes().into(),
                witness_id: public_key,
            };
            add_self_account_row(self.swarm, &self.net, blockchain, account_row)?;
        } else {
            let witness_account_row = account_table
                .get_account_row_by_group_and_group_id(group, 0)
                .expect("witness not found in group {group}");
            let mut witness_public_key = [0; 32];
            witness_account_row
                .public_key
                .to_big_endian(&mut witness_public_key);
            let public_key =
                libcore::crypto::keypair::VerifyingKey::from_bytes(&witness_public_key).unwrap();
            let libp2p_public_key =
                libp2p::identity::ed25519::PublicKey::try_from_bytes(public_key.as_bytes())
                    .expect("couldn't convert libcore's VerifyingKey to libp2p's PublicKey");
            let witness_peer_id =
                PeerId::from_public_key(&libp2p::identity::PublicKey::from(libp2p_public_key));
            tracing::info!(
                "asking witness of group {group} with id {witness_peer_id} for their signature"
            );
            self.swarm
                .behaviour_mut()
                .request_response
                .send_request(&witness_peer_id, PeerToPeerMessage::AskForSignature(tbs));
        }
        Ok(())
    }

    fn get_witness_peer_id(&self, account_table: &mut AccountChain) -> PeerId {
        let (group, _) = account_table.get_next_group_and_id();
        let witness_account_row = account_table
            .get_account_row_by_group_and_group_id(group, 0)
            .expect("witness not found in group {group}");
        let mut witness_public_key = [0; 32];
        witness_account_row
            .public_key
            .to_big_endian(&mut witness_public_key);
        let public_key =
            libcore::crypto::keypair::VerifyingKey::from_bytes(&witness_public_key).unwrap();
        let libp2p_public_key =
            libp2p::identity::ed25519::PublicKey::try_from_bytes(public_key.as_bytes())
                .expect("couldn't convert libcore's VerifyingKey to libp2p's PublicKey");
        let witness_peer_id =
            PeerId::from_public_key(&libp2p::identity::PublicKey::from(libp2p_public_key));
        witness_peer_id
    }
}
