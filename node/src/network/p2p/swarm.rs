use libcore::{
    crypto::keypair::{Keypair, Signature},
    encode::{self, serialize},
    primitives::{
        AccountRow, AccountTable, Blockchain, PeerToPeerMessage, PublishMessage, Transaction,
    },
};
use libp2p::{
    gossipsub::{self, PublishError, ValidationMode},
    mdns,
    request_response::{self, ProtocolSupport},
    swarm::{NetworkBehaviour, SwarmEvent},
    StreamProtocol,
};
use primitive_types::{U256, U512};
use std::{
    error::Error,
    hash::{DefaultHasher, Hash, Hasher},
    iter,
    ops::{Deref, DerefMut},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io,
    sync::{mpsc::Sender, Mutex, OwnedMutexGuard},
};

#[derive(NetworkBehaviour)]
pub struct Behaviour {
    pub gossipsub: gossipsub::Behaviour,
    pub mdns: mdns::tokio::Behaviour,
    pub request_response: request_response::json::Behaviour<PeerToPeerMessage, PeerToPeerMessage>,
}

pub struct Swarm {
    pub behaviour: libp2p::Swarm<Behaviour>,
    pub txpool_tx: Sender<Transaction>,
    pub blockchain: Arc<Mutex<Blockchain>>,
    keypair: Keypair,
    topic: String,
}

pub struct Topic(gossipsub::IdentTopic);

impl From<String> for Topic {
    fn from(topic_string: String) -> Self {
        Topic(gossipsub::IdentTopic::new(topic_string))
    }
}

impl Deref for Swarm {
    type Target = libp2p::Swarm<Behaviour>;
    fn deref(&self) -> &Self::Target {
        &self.behaviour
    }
}

impl DerefMut for Swarm {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.behaviour
    }
}

pub trait IntoLibp2pKeypair {
    #[allow(clippy::wrong_self_convention)]
    fn into_libp2p_keypair(&self) -> libp2p::identity::Keypair;
}

impl IntoLibp2pKeypair for Keypair {
    fn into_libp2p_keypair(&self) -> libp2p::identity::Keypair {
        libp2p::identity::Keypair::ed25519_from_bytes(self.signing_key.to_bytes()).unwrap()
    }
}

impl Swarm {
    pub fn new(
        topic: &str,
        identity: Keypair,
        txpool_tx: Sender<Transaction>,
        blockchain: Arc<Mutex<Blockchain>>,
    ) -> Result<Self, Box<dyn Error>> {
        let swarm = libp2p::SwarmBuilder::with_existing_identity(identity.into_libp2p_keypair())
            .with_tokio()
            .with_tcp(
                libp2p::tcp::Config::default(),
                libp2p::tls::Config::new,
                libp2p::yamux::Config::default,
            )?
            .with_behaviour(|key| {
                let gossipsub_config = libp2p::gossipsub::ConfigBuilder::default()
                    .heartbeat_interval(Duration::from_secs(10))
                    .validation_mode(ValidationMode::Strict)
                    .message_id_fn(|msg: &gossipsub::Message| {
                        // TODO: change hasher
                        let mut s = DefaultHasher::new();
                        msg.data.hash(&mut s);
                        msg.sequence_number.hash(&mut s);
                        gossipsub::MessageId::from(s.finish().to_string())
                    })
                    .duplicate_cache_time(Duration::from_secs(1))
                    .build()
                    // Temporary hack because `build` does not return a proper `std::error::Error`.
                    .map_err(|msg| io::Error::new(io::ErrorKind::Other, msg))?;

                let gossipsub = gossipsub::Behaviour::new(
                    gossipsub::MessageAuthenticity::Signed(key.clone()),
                    gossipsub_config,
                )?;

                let mdns = mdns::tokio::Behaviour::new(
                    mdns::Config::default(),
                    key.public().to_peer_id(),
                )?;

                let req_res_protocols = iter::once((
                    StreamProtocol::new("/net-protocol/1"),
                    ProtocolSupport::Full,
                ));
                let req_res = request_response::json::Behaviour::<
                    PeerToPeerMessage,
                    PeerToPeerMessage,
                >::new(req_res_protocols, Default::default());
                Ok(Behaviour {
                    gossipsub,
                    mdns,
                    request_response: req_res,
                })
            })?
            .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(60)))
            .build();

        Ok(Swarm {
            behaviour: swarm,
            txpool_tx,
            blockchain,
            keypair: identity.clone(),
            topic: topic.to_string(),
        })
    }

    pub fn subscribe_to_topic(&mut self, topic: &str) -> Result<Topic, Box<dyn std::error::Error>> {
        let topic = Topic(gossipsub::IdentTopic::new(topic));
        self.behaviour_mut().gossipsub.subscribe(&topic.0)?;
        Ok(topic)
    }

    pub fn publish(
        &mut self,
        topic: &str,
        data: &[u8],
    ) -> Result<gossipsub::MessageId, PublishError> {
        let topic = gossipsub::IdentTopic::new(topic);
        self.behaviour_mut().gossipsub.publish(topic.clone(), data)
    }

    pub async fn handle_event(&mut self, event: SwarmEvent<BehaviourEvent>) {
        tracing::debug!("Got event {:?}", event);
        match event {
            SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns_event)) => match mdns_event {
                mdns::Event::Discovered(list) => {
                    for (peer_id, _multiaddr) in list {
                        self.behaviour_mut().gossipsub.add_explicit_peer(&peer_id);
                    }
                }
                mdns::Event::Expired(list) => {
                    for (peer_id, _multiaddr) in list {
                        self.behaviour_mut()
                            .gossipsub
                            .remove_explicit_peer(&peer_id);
                    }
                }
            },
            SwarmEvent::Behaviour(BehaviourEvent::Gossipsub(gossipsub::Event::Message {
                propagation_source: peer_id,
                message_id: id,
                message,
            })) => {
                let msg = match encode::deserialize::<PublishMessage>(&message.data) {
                    Ok(val) => val,
                    Err(err) => {
                        tracing::info!(
                            "Conversion error: {}\nGot message: '{}' with id: {id} from peer: {peer_id}",
                            err,
                            String::from_utf8_lossy(&message.data),
                        );
                        return;
                    }
                };
                match msg {
                    PublishMessage::Transaction(tx) => {
                        let result = tx.verify();
                        if result.is_ok() {
                            let _ = self.txpool_tx.send(tx).await;
                        }
                    }
                    PublishMessage::Block(block) => {
                        let blockchain = &mut self.blockchain.lock().await;
                        let is_valid = block.verify_hash();
                        tracing::info!(
                            "got block with hash {:?}, valid = {is_valid}",
                            block.header.hash.clone()
                        );
                        if !is_valid {
                            tracing::info!("got invalid block: {:?}", block.header.hash);
                        }
                        // TODO: A few cases can happen here,
                        // 1.  Node receives a new block whose parent isn't available, in this case
                        //     node should probably inquire from other nodes about the latest state
                        //     of the blockchain.
                        // 2.  Node receives a new block whose prev is available.
                        // 2.1 prev is the top block which means it should be pushed to the chain.
                        // 2.2 prev isn't the top block, in this case the timestamp should be
                        //     checked, if it had been mined earlier than the block available, then
                        //     it should be replaced, however an old block shouldn't be replaced,
                        //     like when a block from several hours ago is published
                        //     block.header.timestamp seems very wrong here, probably the time of event arrival
                        //     should be measured when two blocks arrive around the same time.
                        if blockchain
                            .get_block_by_hash(&block.header.parent_hash)
                            .is_none()
                        {
                            todo!("handle received blocks whose prev isn't available, should probably keep them as pending blocks upto some point in time in case the node isn't up to date with the global blockchain state")
                        } else {
                            let latest_block = blockchain.get_latest_block();
                            if latest_block.header.parent_hash == block.header.parent_hash {
                                if block.header.timestamp < latest_block.header.timestamp {
                                    let _ = blockchain
                                        .replace_trailing_blocks(&latest_block, vec![block]);
                                }
                                return;
                            }
                            if let Err(err) = blockchain.push_block(block.clone()) {
                                tracing::info!("blockchain push_block error: {}", err);
                            }
                        };
                    }
                    PublishMessage::GetAccountTableSize => {
                        let blockchain = self.blockchain.clone().lock_owned().await;
                        let account_table_len = blockchain.get_account_table().accounts().len();
                        if let Ok(len) = TryInto::<u128>::try_into(account_table_len) {
                            self.behaviour_mut().request_response.send_request(
                                &peer_id,
                                PeerToPeerMessage::AccountTableSize(len.into()),
                            );
                        }
                    }
                    PublishMessage::AskForAccountTable => {
                        tracing::info!("{peer_id}: AskForAccountTable");
                        let blockchain = self.blockchain.clone().lock_owned().await;
                        let account_table = blockchain.get_account_table();
                        self.behaviour_mut().request_response.send_request(
                            &peer_id,
                            PeerToPeerMessage::AccountTable(account_table.accounts().clone()),
                        );
                    }
                    PublishMessage::AccountRow(account_row) => {
                        tracing::info!("new account row from {peer_id}");
                        let mut blockchain = self.blockchain.lock().await;
                        let account_table = blockchain.get_account_table_mut();
                        if !account_table.has(&account_row.public_key) {
                            tracing::info!(
                                "updating account_table with group {} and group member {}",
                                account_row.group,
                                account_row.id_in_group
                            );
                            let _ = account_table.add(account_row);
                        }
                    }
                }
            }
            SwarmEvent::Behaviour(BehaviourEvent::RequestResponse(
                request_response::Event::Message { peer, message },
            )) => match message {
                request_response::Message::Request {
                    request_id: _,
                    request,
                    channel,
                } => match request {
                    PeerToPeerMessage::Ok => {
                        _ = self
                            .behaviour_mut()
                            .request_response
                            .send_response(channel, PeerToPeerMessage::Ok);
                    }
                    PeerToPeerMessage::AccountTableSize(peer_account_table_len) => {
                        let blockchain = self.blockchain.clone().lock_owned().await;
                        let account_table_len = blockchain.get_account_table().accounts().len();
                        tracing::info!("peer {peer} sent their account table len: {peer_account_table_len}, ours is {account_table_len}");
                        if <usize as Into<U512>>::into(account_table_len) < peer_account_table_len {
                            _ = self
                                .behaviour_mut()
                                .request_response
                                .send_response(channel, PeerToPeerMessage::Ok);
                            self.behaviour_mut()
                                .request_response
                                .send_request(&peer, PeerToPeerMessage::AskForAccountTable);
                        }
                    }
                    PeerToPeerMessage::AskForAccountTable => {
                        tracing::info!("{peer} is asking for AccountTable");
                        let mut blockchain = self.blockchain.clone().lock_owned().await;
                        let account_table = blockchain.get_account_table_mut();
                        _ = self.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage::AccountTable(account_table.accounts().clone()),
                        );
                        tracing::info!("sent our AccountTable to {peer}");
                    }
                    PeerToPeerMessage::AccountTable(their_account_table_rows) => {
                        tracing::info!("{peer} sent their AccountTable");
                        let mut blockchain = self.blockchain.lock().await;
                        let our_len = blockchain.get_account_table().accounts().len();
                        if our_len < their_account_table_rows.len() {
                            blockchain
                                .set_account_table(AccountTable::new(their_account_table_rows));
                            tracing::info!("AccountTable updated according to peer {peer}");
                        } else {
                            tracing::info!(
                                "{peer} sent their account table but ours wasn't updated"
                            );
                        }
                    }
                    PeerToPeerMessage::GetAccountTableSize => {
                        let blockchain = self.blockchain.clone().lock_owned().await;
                        _ = self.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage::AccountTableSize(
                                blockchain.get_account_table().accounts().len().into(),
                            ),
                        );
                    }
                    PeerToPeerMessage::AskForSignature(tbs) => {
                        // TODO: Probably should take verification info to return a signature
                        let signature = self.keypair.signing_key.sign(tbs.as_slice()).to_vec();
                        _ = self.behaviour_mut().request_response.send_response(
                            channel,
                            PeerToPeerMessage::AccountTableWitnessSignature(signature),
                        );
                    }
                    PeerToPeerMessage::AccountTableWitnessSignature(witness_signature) => {
                        let public_key: U256 = self.keypair.verifying_key.as_bytes().into();
                        let mut blockchain = self.blockchain.clone().lock_owned().await;
                        let account_table = blockchain.get_account_table_mut();
                        let (group, group_id) = account_table.get_next_group_and_id();
                        let account_row = AccountRow {
                            group,
                            id_in_group: group_id,
                            public_key,
                            foreign_platform_keys: vec![],
                            witness_signature: witness_signature.as_slice().into(),
                            witness_id: public_key,
                        };
                        _ = self.add_self_account_row(blockchain, account_row);
                    }
                },
                request_response::Message::Response {
                    request_id: _,
                    response,
                } => match response {
                    PeerToPeerMessage::AccountTableWitnessSignature(witness_signature) => {
                                             tracing::info!("witness {peer} sent their signature");
                        let public_key: U256 = self.keypair.verifying_key.as_bytes().into();
                        let mut blockchain = self.blockchain.clone().lock_owned().await;
                        let account_table = blockchain.get_account_table_mut();
                        let (group, group_id) = account_table.get_next_group_and_id();
                        // NOTE: What if group changes by the time signature arrives?
                        // TODO: Shouldn't peer_id of this message suffice for getting witness' id?
                        let witness_row = account_table
                            .get_account_row_by_group_and_group_id(group, 0)
                            .unwrap();
                        let account_row = AccountRow {
                            group,
                            id_in_group: group_id,
                            public_key,
                            foreign_platform_keys: vec![],
                            witness_signature: witness_signature.as_slice().into(),
                            witness_id: witness_row.public_key,
                        };
                        _ = self.add_self_account_row(blockchain, account_row);
                        tracing::info!("added self account row");
                    }
                    _ => tracing::info!("ignoring response {response:?}"),
                },
            },
            _ => (),
        }
    }

    fn add_self_account_row(
        &mut self,
        mut blockchain: OwnedMutexGuard<Blockchain>,
        account_row: AccountRow,
    ) -> Result<(), Box<dyn Error>> {
        blockchain
            .get_account_table_mut()
            .add(account_row.clone())?;
        tracing::debug!("adding self account row {:?}", account_row);
        let topic = self.topic.clone();
        let msg = PublishMessage::AccountRow(account_row);
        _ = self.publish(&topic, &serialize(&msg).unwrap());
        Ok(())
    }
}

//fn print_type_of<T>(_: &T, info: &str) {
//    println!("{info}: {}", std::any::type_name::<T>());
//}
