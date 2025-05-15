use std::sync::Arc;

use crate::{api, network::p2p::BehaviourEvent};
use libcore::{
    crypto::keypair::Keypair,
    encode::serialize,
    primitives::{Blockchain, PublishMessage, PublishMessageKind, Transaction},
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
    tx_pool_sender: Sender<Transaction>,
    tx_pool_brx: broadcast::Receiver<Transaction>,
}

impl<'a> EventLoop<'a> {
    pub fn new(
        swarm: &'a mut Swarm,
        net: String,
        blockchain: Arc<Mutex<Blockchain>>,
        keypair: Keypair,
        tx_pool_sender: Sender<Transaction>,
        tx_pool_brx: broadcast::Receiver<Transaction>,
    ) -> EventLoop<'a> {
        Self {
            swarm,
            net,
            blockchain,
            keypair,
            tx_pool_sender,
            tx_pool_brx,
        }
    }

    pub async fn run(
        mut self,
        mut api_rx: Receiver<api::types::Data>,
        mut http_server: JoinHandle<()>,
    ) -> anyhow::Result<()> {
        loop {
            select! {
                event = self.swarm.select_next_some() => handlers::swarm::handle_event(
                    self.swarm,
                    &mut self.blockchain,
                    event,
                    self.tx_pool_sender.clone()
                ).await,
                msg = api_rx.recv() => if let Some(message) = msg {
                    handlers::api::handle_command(
                        self.swarm,
                        self.net.clone(),
                        &mut self.blockchain,
                        &mut self.keypair,
                        self.tx_pool_sender.clone(),
                        message
                    ).await
                },
                msg = self.tx_pool_brx.recv() => if msg.is_ok() {
                    let trx = msg.unwrap();
                    let mut bc = self.blockchain.lock().await;
                    let ledger = bc.get_ledger_mut();
                    ledger.add_transactions(trx.clone());
                    tracing::info!("publishing tx_pool forwarded transaction");
                    let _ = self.swarm.publish(
                        &self.net,
                        &serialize(&PublishMessage {
                            sender_pubkey: self.keypair.u256_pubkey(),
                            message: PublishMessageKind::Transaction(trx),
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

    pub async fn initiate_node(&mut self) -> anyhow::Result<()> {
        self.try_wait_for_peers().await?;
        // FIXME: If two nodes start at the same time and initialize the blockchain,
        // both would become witness of group 0
        if !self.swarm.connected_peers().collect::<Vec<_>>().is_empty() {
            tracing::debug!("found peers, asking for account table");
            self.get_live_account_table().await?;
        }
        // else {
        //     tracing::info!("no peers found, adding self to account table");
        // }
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
                            self.tx_pool_sender.clone(),
                            request_response::Event::Message { peer, message }
                        ).await;
                    } else {
                        tracing::debug!("got irrelevant event during initialization {event:?}");
                    }
                }
            }
        }
    }
}
