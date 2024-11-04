use std::{error::Error, sync::Arc};

use crate::{api, network::p2p::BehaviourEvent, NodeContext};
use libcore::{
    crypto::keypair::Keypair,
    encode::serialize,
    primitives::{AccountRow, Block, Blockchain, PeerToPeerMessage, PublishMessage},
};
use libp2p::{
    futures::StreamExt,
    mdns,
    request_response::{self, Message},
    swarm::SwarmEvent,
};
use primitive_types::{U256, U512};
use tokio::{select, sync::{mpsc, Mutex}};

use crate::network::p2p::Swarm;

pub struct StartupEventLoop<'a> {
    net: String,
    swarm: &'a mut Swarm,
    blockchain: Arc<Mutex<Blockchain>>,
    keypair: Keypair,
}

impl<'a> StartupEventLoop<'a> {
    pub fn new(
        swarm: &'a mut Swarm,
        net: String,
        blockchain: Arc<Mutex<Blockchain>>,
        keypair: Keypair,
    ) -> StartupEventLoop<'a> {
        Self {
            swarm,
            net,
            blockchain,
            keypair,
        }
    }

    pub async fn run(self) -> Result<(), Box<dyn Error>> {
        Ok(())
    }

    pub async fn initiate_node(&mut self) {
        self.try_wait_for_peers().await.unwrap();
        if !self.swarm.connected_peers().collect::<Vec<_>>().is_empty() {
            _ = self.get_live_account_table().await;
        }
    }

    async fn try_wait_for_peers(&mut self) -> Result<(), Box<dyn Error>> {
        let sleep = tokio::time::sleep(tokio::time::Duration::from_secs(5));
        tokio::pin!(sleep);
        loop {
            select! {
                _ = &mut sleep => {
                  return Ok(())
                }
                event = self.swarm.select_next_some() => {
                    if let SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns_event)) = event {
                        match mdns_event {
                            mdns::Event::Discovered(list) => {
                                for (peer_id, _multiaddr) in list {
                                    self.swarm.behaviour_mut().gossipsub.add_explicit_peer(&peer_id);
                                }
                            },
                            mdns::Event::Expired(list) => {
                                for (peer_id, _multiaddr) in list {
                                    self.swarm.behaviour_mut()
                                        .gossipsub
                                        .remove_explicit_peer(&peer_id);
                                }
                            }
                        }
                    }
                },
            }
        }
    }

    async fn handle_request_response_event(
        &mut self,
        event: request_response::Event<PeerToPeerMessage, PeerToPeerMessage>,
    ) {
        if let request_response::Event::Message { peer, message } = event {
            match message {
                request_response::Message::Request {
                    request_id: _,
                    request,
                    channel,
                } => match request {
                    PeerToPeerMessage::Ok => {
                        _ = self
                            .swarm
                            .behaviour_mut()
                            .request_response
                            .send_response(channel, PeerToPeerMessage::Ok);
                    }
                    PeerToPeerMessage::AccountTableSize(peer_account_table_len) => {
                        let blockchain = self.blockchain.clone().lock_owned().await;
                        let account_table_len = blockchain.get_account_table().accounts().len();
                        tracing::info!("peer {peer} sent their account table len: {peer_account_table_len}, ours is {account_table_len}");
                        if <usize as Into<U512>>::into(account_table_len) < peer_account_table_len {
                            self.swarm
                                .behaviour_mut()
                                .request_response
                                .send_request(&peer, PeerToPeerMessage::AskForAccountTable);
                        }
                        _ = self
                            .swarm
                            .behaviour_mut()
                            .request_response
                            .send_response(channel, PeerToPeerMessage::Ok);
                    }
                    PeerToPeerMessage::AskForAccountTable => {
                        tracing::info!("{} is asking for AccountTable", peer);
                        let mut blockchain = self.blockchain.lock().await;
                        let account_table = blockchain.get_account_table_mut();
                        _ = self.swarm.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage::AccountTable(account_table.clone()),
                        );
                    }
                    PeerToPeerMessage::AccountTable(their_account_table) => {
                        let mut blockchain = self.blockchain.lock().await;
                        let our_len = blockchain.get_account_table().accounts().len();
                        if our_len < their_account_table.accounts().len() {
                            blockchain.set_account_table(their_account_table);
                        }
                    }
                    PeerToPeerMessage::GetAccountTableSize => {
                        let blockchain = self.blockchain.lock().await;
                        _ = self.swarm.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage::AccountTableSize(
                                blockchain.get_account_table().accounts().len().into(),
                            ),
                        );
                    }
                },
                request_response::Message::Response {
                    request_id: _,
                    response: _,
                } => (),
            }
        }
    }

    async fn get_live_account_table(&mut self) -> Result<(), Box<dyn Error>> {
        if let Err(err) = self.swarm.publish(
            &self.net,
            &serialize(&PublishMessage::GetAccountTableSize).unwrap(),
        ) {
            return Err(err.into());
        };
        let sleep = tokio::time::sleep(tokio::time::Duration::from_secs(10));
        tokio::pin!(sleep);
        loop {
            select! {
                _ = &mut sleep => {
                    // TODO: add own key to account table
                    let mut blockchain = self.blockchain.lock().await;
                    let account_table = blockchain.get_account_table_mut();
                    let public_key = self.keypair.verifying_key.as_bytes();
                    let public_key: U256 = public_key.into();
                    if !account_table.has(&public_key) {
                        // TODO: assign id and group according to blockchain
                        let account_row = AccountRow {
                            group: 0,
                            id_in_group: 0,
                            public_key,
                            foreign_platform_keys: vec![]
                        };
                        blockchain.get_account_table_mut().add(account_row.clone())?;
                        let msg = PublishMessage::AccountRow(account_row);
                        self.swarm.publish(
                            &self.net,
                            &serialize(&msg).unwrap()
                        )?;
                    }
                    return Ok(())
                }
                event = self.swarm.select_next_some() => {
                    if let SwarmEvent::Behaviour(
                        BehaviourEvent::RequestResponse(
                            request_response::Event::Message { peer, message }
                        )
                    ) = event {
                        self.handle_request_response_event(request_response::Event::Message{ peer, message }).await;
                    }
                }
            }
        }
    }
}
