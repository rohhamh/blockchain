use std::sync::Arc;

use crate::{api, common::add_self_to_account_chain, network::p2p::BehaviourEvent};
use anyhow::Result;
use libcore::{
    crypto::keypair::Keypair,
    encode::serialize,
    primitives::{Blockchain, MultiTransaction, PublishMessage, PublishMessageKind},
};
use libp2p::{futures::StreamExt, mdns, request_response, swarm::SwarmEvent};
use tokio::{
    select,
    sync::{
        broadcast,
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
    trx_pool_sender: Sender<MultiTransaction>,
    trx_pool_brx: broadcast::Receiver<MultiTransaction>,
}

impl<'a> EventLoop<'a> {
    pub fn new(
        swarm: &'a mut Swarm,
        net: String,
        blockchain: Arc<Mutex<Blockchain>>,
        keypair: Keypair,
        tx_pool_sender: Sender<MultiTransaction>,
        tx_pool_brx: broadcast::Receiver<MultiTransaction>,
    ) -> EventLoop<'a> {
        Self {
            swarm,
            net,
            blockchain,
            keypair,
            trx_pool_sender: tx_pool_sender,
            trx_pool_brx: tx_pool_brx,
        }
    }

    pub async fn run(
        mut self,
        mut api_rx: Receiver<api::types::Data>,
        mut http_server: JoinHandle<()>,
    ) -> Result<()> {
        loop {
            select! {
                event = self.swarm.select_next_some() => handlers::swarm::handle_event(
                    self.swarm,
                    &mut self.blockchain,
                    event,
                    self.trx_pool_sender.clone()
                ).await,
                api_cmd = api_rx.recv() => if let Some(message) = api_cmd {
                    handlers::api::handle_command(
                        self.swarm,
                        self.net.clone(),
                        &mut self.blockchain,
                        &mut self.keypair,
                        self.trx_pool_sender.clone(),
                        message
                    ).await
                },
                msg = self.trx_pool_brx.recv() => if msg.is_ok() {
                    let mtrx = msg.unwrap();
                    let mut bc = self.blockchain.lock().await;
                    let ledger = bc.get_ledger_mut();
                    ledger.add_from_multi_transaction(mtrx.clone())?;
                    tracing::info!("publishing tx_pool forwarded transaction");
                    let _ = self.swarm.publish(
                        &self.net,
                        &serialize(&PublishMessage {
                            sender_pubkey: self.keypair.u256_pubkey(),
                            message: PublishMessageKind::MultiTransaction(mtrx),
                        })?
                    );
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

    pub async fn initiate_node(&mut self) -> Result<()> {
        self.try_wait_for_peers().await?;
        // FIXME: If two nodes start at the same time and initialize the blockchain,
        // both would become witness of group 0
        if !self.swarm.connected_peers().collect::<Vec<_>>().is_empty() {
            tracing::debug!("found peers, asking for account chain");
            self.get_live_account_chain().await?;
            self.get_live_ledger().await?;
        } else {
            tracing::info!("no peers found");
        }
        if let Err(err) =
            add_self_to_account_chain(self.swarm, self.blockchain.clone().lock().await)
        {
            tracing::warn!("error adding self to account chain: {err}")
        }

        Ok(())
    }

    async fn try_wait_for_peers(&mut self) -> Result<()> {
        let sleep = tokio::time::sleep(tokio::time::Duration::from_secs(5));
        tokio::pin!(sleep);
        tracing::info!("waiting for peers to be found");
        let mut added_peers = false;
        loop {
            select! {
                _ = &mut sleep => {
                    if added_peers && self.swarm.connected_peers().collect::<Vec<_>>().is_empty() {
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

    async fn get_live_account_chain(&mut self) -> Result<()> {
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
        tracing::debug!("asking peers for their account chain");
        loop {
            select! {
                _ = &mut sleep => {
                    tracing::debug!("peer account chain check timed out");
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
                            self.trx_pool_sender.clone(),
                            request_response::Event::Message { peer, message }
                        ).await;
                    } else {
                        tracing::debug!("got irrelevant event during initialization {event:?}");
                    }
                }
            }
        }
    }

    async fn get_live_ledger(&mut self) -> Result<()> {
        if let Err(err) = self.swarm.publish(
            &self.net,
            &serialize(&PublishMessage {
                sender_pubkey: self.keypair.u256_pubkey(),
                message: PublishMessageKind::GetLedgerSize,
            })?,
        ) {
            return Err(err.into());
        };
        let sleep = tokio::time::sleep(tokio::time::Duration::from_secs(10));
        tokio::pin!(sleep);
        tracing::debug!("asking peers for their ledger");
        loop {
            select! {
                _ = &mut sleep => {
                    tracing::debug!("peer ledger check timed out");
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
                            self.trx_pool_sender.clone(),
                            request_response::Event::Message { peer, message }
                        ).await;
                    } else {
                        tracing::debug!("got irrelevant event during ledger initialization {event:?}");
                    }
                }
            }
        }
    }
}
