use std::sync::Arc;

use crate::{
    api,
    common::{add_self_account_row, get_account_chain_next_witnesses},
    network::p2p::BehaviourEvent,
};
use handlers::api_data;
use libcore::{
    crypto::keypair::{Keypair, Signature},
    encode::serialize,
    primitives::{
        AccountRow, Blockchain, PeerToPeerMessage, PeerToPeerMessageKind, PublishMessage,
        PublishMessageKind,
    },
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
    ) -> anyhow::Result<()> {
        loop {
            select! {
                event = self.swarm.select_next_some() => handlers::swarm::handle_event(self.swarm, &mut self.blockchain, event).await,
                msg = api_rx.recv() => if let Some(message) = msg {
                    api_data::handle_command(
                        self.swarm,
                        self.net.clone(),
                        &mut self.blockchain,
                        &mut self.keypair,
                        message
                    ).await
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

    pub async fn initiate_node(&mut self) -> anyhow::Result<()> {
        self.try_wait_for_peers().await?;
        // FIXME: If two nodes start at the same time and initialize the blockchain,
        // both would become witness of group 0
        if !self.swarm.connected_peers().collect::<Vec<_>>().is_empty() {
            tracing::debug!("found peers, asking for account table");
            self.get_live_account_table().await?;
        } else {
            tracing::info!("no peers found, adding self to account table");
        }
        // self.check_add_self_to_account_table().await?;
        Ok(())
    }

    async fn try_wait_for_peers(&mut self) -> anyhow::Result<()> {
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
                    //tracing::debug!("list of discovered peers {list:?}");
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

    async fn get_live_account_table(&mut self) -> anyhow::Result<()> {
        if let Err(err) = self.swarm.publish(
            &self.net,
            &serialize(&PublishMessage {
                sender_pubkey: self.keypair.u256_pubkey(),
                message: PublishMessageKind::GetAccountChainSize,
            })?,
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
                    // self.check_add_self_to_account_table().await?;
                    return Ok(())
                }
                event = self.swarm.select_next_some() => {
                    if let SwarmEvent::Behaviour(
                        BehaviourEvent::RequestResponse(
                            request_response::Event::Message { peer, message }
                        )
                    ) = event {
                        sleep
                            .as_mut()
                            .reset(tokio::time::Instant::now() + tokio::time::Duration::from_secs(2));
                        handlers::swarm::request_response::handle_request_response_event(
                            self.swarm,
                            &self.net,
                            self.blockchain.clone(),
                            &mut self.keypair,
                            request_response::Event::Message { peer, message }
                        ).await;
                    } else {
                        tracing::debug!("got irrelevant event during initialization {event:?}");
                    }
                }
            }
        }
    }

    async fn check_add_self_to_account_table(&mut self) -> anyhow::Result<()> {
        // TODO: add own key to account table
        let mut blockchain = self.blockchain.clone().lock_owned().await;
        let account_chain = blockchain.get_account_chain_mut();
        let public_key: U256 = self.keypair.signing_key.verifying_key().as_bytes().into();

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
            let witnesses = get_account_chain_next_witnesses(account_chain)?;
            tracing::info!("our witnesses are {witnesses:?}");
            witnesses.iter().for_each(|w| {
                let witness_peer_id = w.as_libp2p_peer_id();
                tracing::info!(
                    "asking witness of group {group} with id {witness_peer_id} for their signature"
                );
                // TODO: change this so accounts are added only after the first transaction 
                // FIXME: this is buggy in a for loop different validators
                self.swarm.behaviour_mut().request_response.send_request(
                    &witness_peer_id,
                    PeerToPeerMessage {
                        sender_pubkey: self.keypair.u256_pubkey(),
                        // TODO: change it into something like AskForRegistrationSignature
                        // and add verification on the receiver
                        message: PeerToPeerMessageKind::AskForSignature(tbs.clone()),
                    },
                );
            });
        }
        Ok(())
    }
}
