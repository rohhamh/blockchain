use anyhow::Result;
use libcore::{
    crypto::{
        hash::{Digest, Sha3_256},
        keypair::Keypair,
    },
    primitives::PeerToPeerMessage,
};
use libp2p::{
    autonat, dcutr,
    gossipsub::{self, PublishError, ValidationMode},
    identify, kad, mdns,
    multiaddr::Protocol,
    request_response::{self, OutboundRequestId, ProtocolSupport, ResponseChannel},
    swarm::{behaviour::toggle::Toggle, NetworkBehaviour},
    Multiaddr, PeerId, StreamProtocol,
};
use std::{
    iter,
    ops::{Deref, DerefMut},
    str::FromStr,
    time::Duration,
};
use tokio::io;

#[derive(NetworkBehaviour)]
pub struct Behaviour {
    pub gossipsub: gossipsub::Behaviour,
    pub mdns: Toggle<mdns::tokio::Behaviour>,
    pub request_response: request_response::json::Behaviour<PeerToPeerMessage, PeerToPeerMessage>,
    pub kad: Toggle<kad::Behaviour<kad::store::MemoryStore>>,
    pub identify: identify::Behaviour,
    pub autonat: autonat::Behaviour,
    pub dcutr: dcutr::Behaviour,
}

pub struct Swarm {
    pub behaviour: libp2p::Swarm<Behaviour>,
    pub keypair: Keypair,
    pub topic: String,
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

pub struct SwarmConfig<'a> {
    pub topic: &'a str,
    pub identity: Keypair,
    pub mdns: bool,
    pub kad: bool,
    pub bootnodes: Vec<String>,
}

impl Swarm {
    pub fn new(config: SwarmConfig) -> Result<Self> {
        let kp = config.identity.into_libp2p_keypair();
        let swarm = libp2p::SwarmBuilder::with_existing_identity(kp.clone())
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
                        let mut state = Sha3_256::new();
                        state.update(&msg.data);
                        if let Some(seq) = msg.sequence_number {
                            state.update(seq.to_be_bytes());
                        }
                        let hash = state.finalize();
                        gossipsub::MessageId::from(hash.to_vec())
                    })
                    .duplicate_cache_time(Duration::from_secs(1))
                    .build()
                    // Temporary hack because `build` does not return a proper `std::error::Error`.
                    .map_err(io::Error::other)?;

                let gossipsub = gossipsub::Behaviour::new(
                    gossipsub::MessageAuthenticity::Signed(key.clone()),
                    gossipsub_config,
                )?;

                let mdns = if config.mdns {
                    Some(mdns::tokio::Behaviour::new(
                        mdns::Config::default(),
                        key.public().to_peer_id(),
                    )?)
                } else {
                    None
                };

                let req_res_protocols = iter::once((
                    StreamProtocol::new("/net-protocol/1"),
                    ProtocolSupport::Full,
                ));
                let req_res = request_response::json::Behaviour::<
                    PeerToPeerMessage,
                    PeerToPeerMessage,
                >::new(req_res_protocols, Default::default());

                let peer_id = kp.public().clone().to_peer_id();
                let mem = kad::store::MemoryStore::new(peer_id);

                let k = if config.kad {
                    // TODO: Check if Kademlia works
                    let mut k: kad::Behaviour<kad::store::MemoryStore> =
                        kad::Behaviour::new(peer_id, mem);

                    k.add_address(&peer_id, "/ip4/127.0.0.1".parse().unwrap());

                    let mut has_other_peers_as_bootnode = false;
                    for addr in &config.bootnodes {
                        let multi_addr = Multiaddr::from_str(addr)?;
                        tracing::info!("adding bootnode {:?}", multi_addr);
                        let parsed_peer = match multi_addr.iter().last() {
                            Some(Protocol::P2p(p)) => p,
                            Some(_) | None => return Err("peer id not found in multi addr".into()),
                        };
                        if parsed_peer != peer_id {
                            has_other_peers_as_bootnode = true;
                        }
                        k.add_address(&parsed_peer, multi_addr);
                        tracing::debug!("added bootnode {}", parsed_peer);
                    }

                    if has_other_peers_as_bootnode {
                        if let Err(e) = k.bootstrap() {
                            tracing::error!("error bootstraping Kademlia: {e}");
                            return Err(e.into());
                        }
                    }
                    Some(k)
                } else {
                    None
                };

                let id = identify::Behaviour::new(identify::Config::new(
                    "ipfs/0.1.0".into(),
                    kp.public(),
                ));

                let autonat = autonat::Behaviour::new(peer_id, Default::default());

                let dcutr = dcutr::Behaviour::new(peer_id);

                Ok(Behaviour {
                    gossipsub,
                    mdns: mdns.into(),
                    request_response: req_res,
                    kad: k.into(),
                    identify: id,
                    autonat,
                    dcutr,
                })
            })?
            .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(60)))
            .build();

        Ok(Swarm {
            behaviour: swarm,
            keypair: config.identity.clone(),
            topic: config.topic.to_string(),
        })
    }

    pub fn subscribe_to_topic(&mut self, topic: &str) -> anyhow::Result<Topic> {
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
}

pub trait SwarmApi {
    fn send_request(&mut self, peer_id: &PeerId, message: PeerToPeerMessage);
    fn send_response(
        &mut self,
        channel: ResponseChannel<PeerToPeerMessage>,
        message: PeerToPeerMessage,
    ) -> Result<(), PeerToPeerMessage>;
    fn publish(&mut self, topic: &str, data: &[u8]) -> Result<gossipsub::MessageId, PublishError>;
}

impl SwarmApi for Swarm {
    fn send_request(&mut self, peer_id: &PeerId, message: PeerToPeerMessage) {
        let _ = self
            .behaviour_mut()
            .request_response
            .send_request(peer_id, message);
    }

    fn send_response(
        &mut self,
        channel: ResponseChannel<PeerToPeerMessage>,
        message: PeerToPeerMessage,
    ) -> Result<(), PeerToPeerMessage> {
        self.behaviour_mut()
            .request_response
            .send_response(channel, message)
    }

    fn publish(&mut self, topic: &str, data: &[u8]) -> Result<gossipsub::MessageId, PublishError> {
        let topic = gossipsub::IdentTopic::new(topic);
        self.behaviour_mut().gossipsub.publish(topic, data)
    }
}

//fn print_type_of<T>(_: &T, info: &str) {
//    println!("{info}: {}", std::any::type_name::<T>());
//}
