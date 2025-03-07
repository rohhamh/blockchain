use libcore::{
    crypto::{
        hash::{Digest, Sha3_256},
        keypair::Keypair,
    },
    primitives::PeerToPeerMessage,
};
use libp2p::{
    autonat,
    gossipsub::{self, PublishError, ValidationMode},
    identify, kad, mdns,
    dcutr,
    request_response::{self, ProtocolSupport},
    swarm::{behaviour::toggle::Toggle, NetworkBehaviour},
    PeerId, StreamProtocol,
};
use std::{
    error::Error,
    iter,
    ops::{Deref, DerefMut},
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

// TODO: have it configurable
const BOOTNODES: [(&str, &str); 1] = [(
    "12D3KooWFUDUf41FRVgjd1L9xP7MC4NWjzUkh8zDe5fpbN8fjo12",
    "/ip4/51.254.199.6/tcp/49868",
)];

impl Swarm {
    pub fn new(topic: &str, identity: Keypair) -> Result<Self, Box<dyn Error>> {
        let kp = identity.into_libp2p_keypair();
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
                    .map_err(|msg| io::Error::new(io::ErrorKind::Other, msg))?;

                let gossipsub = gossipsub::Behaviour::new(
                    gossipsub::MessageAuthenticity::Signed(key.clone()),
                    gossipsub_config,
                )?;

                //let mdns = mdns::tokio::Behaviour::new(
                //    mdns::Config::default(),
                //    key.public().to_peer_id(),
                //)?;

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

                // TODO: Check if Kademlia works
                let mut k: kad::Behaviour<kad::store::MemoryStore> =
                    kad::Behaviour::new(peer_id, mem);

                k.add_address(&peer_id, "/ip4/127.0.0.1".parse().unwrap());

                if !BOOTNODES
                    .iter()
                    .filter(|(peer, _addr)| *peer != peer_id.to_string())
                    .collect::<Vec<_>>()
                    .is_empty()
                {
                    for (peer_id, addr) in &BOOTNODES {
                        let parsed_peer = &peer_id.parse::<PeerId>()?;
                        tracing::info!("adding bootnode {:?}", parsed_peer);
                        k.add_address(&peer_id.parse()?, addr.parse()?);
                    }

                    if let Err(e) = k.bootstrap() {
                        tracing::error!("error bootstraping Kademlia: {e}");
                        return Err(e.into());
                    }
                }

                let id = identify::Behaviour::new(identify::Config::new(
                    "ipfs/0.1.0".into(),
                    kp.public(),
                ));

                let autonat = autonat::Behaviour::new(peer_id, Default::default());

                let dcutr = dcutr::Behaviour::new(peer_id);

                Ok(Behaviour {
                    gossipsub,
                    mdns: None.into(),
                    request_response: req_res,
                    kad: Some(k).into(),
                    identify: id,
                    autonat,
                    dcutr,
                })
            })?
            .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(60)))
            .build();

        Ok(Swarm {
            behaviour: swarm,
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
}

//fn print_type_of<T>(_: &T, info: &str) {
//    println!("{info}: {}", std::any::type_name::<T>());
//}
