use std::{error::Error, sync::Arc};

use crate::{api, common::add_self_account_row, network::p2p::BehaviourEvent};
use libcore::{
    crypto::keypair::{Keypair, Signature},
    encode::serialize,
    primitives::{self, AccountRow, Blockchain, PeerToPeerMessage, PublishMessage},
};
use libp2p::{futures::StreamExt, mdns, request_response, swarm::SwarmEvent};
use primitive_types::U256;
use tokio::{
    select,
    sync::{mpsc::Receiver, Mutex},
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
        mut http_server: JoinHandle<()>,
    ) -> Result<(), Box<dyn Error>> {
        loop {
            select! {
                event = self.swarm.select_next_some() => handlers::swarm::handle_event(self.swarm, &mut self.blockchain, event).await,
                msg = api_rx.recv() => if let Some(message) = msg {
                    let result = async {
                        match message.command {
                            api::Command::MakeTransaction(api_trx) => {
                                if api_trx.recipient.len() != 32 {
                                    return Err("invalid recipient address".into())
                                }
                                let mut tx = primitives::Transaction::new(api_trx.into(), None, None, None, None, "default".to_string());
                                if let Err(error) = tx.sign_and_set_sender(&mut self.keypair) {
                                    return Err(Box::from(error.to_string()))
                                }
                                if let Err(error) = tx.hash() { return Err(Box::from(error.to_string())) }
                                let mut blockchain = self.blockchain.lock().await;
                                let account_chain = blockchain.get_account_chain_mut();
                                let Some(my_row) = account_chain.get_account_row(&self.keypair.verifying_key.as_bytes().into()) else {
                                    let error = "self account row not found";
                                    tracing::error!(error);
                                    return Err(error.into())
                                };
                                // NOTE: Temp solution until proper witness handling is added, we can't
                                // really sign our transaction ourselves even if we are a witness
                                if my_row.is_witness() {
                                    tracing::debug!("signing as witness our own transaction");
                                    let Ok(_signature) = tx.sign_as_witness(&mut self.keypair.signing_key) else {
                                        return Err("error making witness signature".into())
                                    };
                                    tracing::trace!("serializing tx {tx:?}");
                                    let serialized_tx = match serialize(&PublishMessage::Transaction(tx.clone())) {
                                        Ok(v) => v,
                                        Err(e) => {
                                            tracing::error!("error serializing transaction: {e}");
                                            return Err("error serializing transaction".into())
                                        }
                                    };
                                    tracing::debug!("publishing tx {tx:?} to net {}", self.net);
                                    if let Err(err) = self.swarm.publish(&self.net, &serialized_tx) {
                                        tracing::error!(
                                            "error publishing trx {tx:?} with serialization {serialized_tx:?}: {err}"
                                        );
                                        return Err("error publishing transaction: {e}".into())
                                    }
                                    blockchain.get_ledger_mut().push_transaction(tx.sender.unwrap(), tx);
                                    return Ok(())
                                }
                                let witness = account_chain.get_witness_row(my_row.group).unwrap();
                                tracing::trace!("sending tx {tx:?} to witness {witness:?}");
                                self
                                    .swarm
                                    .behaviour_mut()
                                    .request_response
                                    .send_request(
                                        &witness.as_libp2p_peer_id(),
                                        PeerToPeerMessage::TrxForSignature(tx)
                                    );
                                Ok(())
                            },
                        }
                    }.await;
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
        // FIXME: If two nodes start at the same time and initialize the blockchain,
        // both would become witness of group 0
        if !self.swarm.connected_peers().collect::<Vec<_>>().is_empty() {
            tracing::debug!("found peers, asking for account table");
            self.get_live_account_table().await?;
            self.check_add_self_to_account_table().await?;
        } else {
            tracing::info!("no peers found, adding self to account table");
            self.check_add_self_to_account_table().await?;
        }
        Ok(())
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
                    // TODO: Doing this here would be unexpected behaviour considering the name of
                    // the function, would be better to return an error and have the caller call `check_add_self_to_account_table`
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
        let account_chain = blockchain.get_account_chain_mut();
        let public_key: U256 = self.keypair.verifying_key.as_bytes().into();

        if account_chain.has(&public_key) {
            tracing::debug!("account chain already has public key {public_key}");
            return Ok(());
        }

        let (group, group_id) = account_chain.get_next_group_and_id();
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
            let witness_account_row = account_chain
                .get_witness_row(group)
                .expect("witness not found in group {group}");
            let witness_peer_id = witness_account_row.as_libp2p_peer_id();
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
}
