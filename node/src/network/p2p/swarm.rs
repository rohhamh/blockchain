use libcore::{
    crypto::keypair::Keypair,
    encode,
    primitives::{Blockchain, PeerToPeerMessage, PublishMessage, Transaction},
};
use libp2p::{
    gossipsub::{self, PublishError, ValidationMode},
    mdns,
    request_response::{self, ProtocolSupport},
    swarm::{NetworkBehaviour, SwarmEvent},
    StreamProtocol,
};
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
    sync::{mpsc::Sender, Mutex},
};

use crate::event_loop::handlers;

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
                handlers::publish_message::handle_publish_message(
                    self,
                    self.blockchain.clone(),
                    msg,
                    peer_id,
                ).await;
            }
            SwarmEvent::Behaviour(BehaviourEvent::RequestResponse(request_response_event)) => {
                handlers::request_response::handle_request_response_event(
                    self,
                    &self.topic.clone(),
                    self.blockchain.clone(),
                    &mut self.keypair.clone(),
                    request_response_event,
                )
                .await;
            }
            _ => (),
        }
    }
}

//fn print_type_of<T>(_: &T, info: &str) {
//    println!("{info}: {}", std::any::type_name::<T>());
//}
