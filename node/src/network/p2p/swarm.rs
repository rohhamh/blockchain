use libcore::{
    crypto::keypair::Keypair,
    encode,
    types::{Blockchain, Transaction},
};
use libp2p::{
    gossipsub::{self, PublishError, ValidationMode},
    mdns,
    swarm::{NetworkBehaviour, SwarmEvent},
};
use std::{
    error::Error,
    hash::{DefaultHasher, Hash, Hasher},
    ops::{Deref, DerefMut},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io,
    sync::{mpsc::Sender, Mutex},
};

#[derive(NetworkBehaviour)]
pub struct Behaviour {
    pub gossipsub: gossipsub::Behaviour,
    pub mdns: mdns::tokio::Behaviour,
}

pub struct Swarm {
    pub behaviour: libp2p::Swarm<Behaviour>,
    pub txpool_tx: Sender<Transaction>,
    pub blockchain: Arc<Mutex<Blockchain>>,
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

trait IntoLibp2pKeypair {
    #[allow(clippy::wrong_self_convention)]
    fn into_libp2p_keypair(&mut self) -> libp2p::identity::Keypair;
}

impl IntoLibp2pKeypair for Keypair {
    fn into_libp2p_keypair(&mut self) -> libp2p::identity::Keypair {
        libp2p::identity::Keypair::ed25519_from_bytes(self.signing_key.to_bytes()).unwrap()
    }
}

impl Swarm {
    pub fn new(
        identity: &mut Keypair,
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
                        let mut s = DefaultHasher::new();
                        msg.data.hash(&mut s);
                        gossipsub::MessageId::from(s.finish().to_string())
                    })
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
                Ok(Behaviour { gossipsub, mdns })
            })?
            .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(60)))
            .build();

        Ok(Swarm {
            behaviour: swarm,
            txpool_tx,
            blockchain,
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
        match event {
            SwarmEvent::NewListenAddr { address, .. } => println!("Listening on {address:?}"),
            SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns_event)) => match mdns_event {
                mdns::Event::Discovered(list) => {
                    for (peer_id, _multiaddr) in list {
                        println!("mDNS discovered a new peer: {peer_id}");
                        self.behaviour_mut().gossipsub.add_explicit_peer(&peer_id);
                    }
                }
                mdns::Event::Expired(list) => {
                    for (peer_id, _multiaddr) in list {
                        println!("mDNS discover peer has expired: {peer_id}");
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
                let msg = match encode::deserialize::<libcore::types::Message>(&message.data) {
                    Ok(val) => val,
                    Err(err) => {
                        println!(
                            "Conversion error: {}\nGot message: '{}' with id: {id} from peer: {peer_id}",
                            err,
                            String::from_utf8_lossy(&message.data),
                        );
                        return;
                    }
                };
                match msg {
                    libcore::types::Message::Transaction(tx) => {
                        let result = tx.verify();
                        if result.is_ok() {
                            let _ = self.txpool_tx.send(tx).await;
                        }
                    }
                    libcore::types::Message::Block(block) => {
                        let blockchain = &mut self.blockchain.lock().await;
                        let is_valid = block.verify_hash();
                        println!(
                            "got block with hash {:?}, valid = {is_valid}",
                            block.header.hash.clone()
                        );
                        if !is_valid {
                            println!("got invalid block: {:?}", block.header.hash);
                        }
                        // TODO: A few cases can happen here,
                        // 1.  Node receives a new block whose prev isn't available, in this case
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
                            .get_block_by_hash(&block.header.prev_block_hash)
                            .is_none()
                        {
                            todo!("handle received blocks whose prev isn't available, should probably keep them as pending blocks upto some point in time in case the node isn't up to date with the global blockchain state")
                        } else {
                            let latest_block = blockchain.get_latest_block();
                            if latest_block.header.prev_block_hash == block.header.prev_block_hash {
                                if block.header.timestamp < latest_block.header.timestamp {
                                    let blockchain = &mut self.blockchain.lock().await;
                                    let _ = blockchain
                                        .replace_trailing_blocks(latest_block, vec![block]);
                                }
                                return;
                            }
                            if let Err(err) = blockchain.push_block(&block) {
                                println!("blockchain update error: {}", err);
                            }
                        };
                    }
                }
            }
            //SwarmEvent::IncomingConnection { send_back_addr, .. } => {
            //    println!("Incoming Connection from {send_back_addr}")
            //}
            //SwarmEvent::ConnectionClosed {
            //    endpoint: ConnectedPoint::Dialer { address, .. },
            //    ..
            //} => println!("ConnectionClosed: {address}",),
            //SwarmEvent::ConnectionEstablished {
            //    endpoint: ConnectedPoint::Dialer { address, .. },
            //    ..
            //} => {
            //    println!("ConnectionEstablished: {address}");
            //}
            //SwarmEvent::Behaviour(event) => println!("{event:?}"),
            //x => {
            //    println!("Unhandled event: {:?}", x);
            //    print_type_of(&x, "Unhandled event type name");
            //}
            _ => (),
        }
    }
}

//fn print_type_of<T>(_: &T, info: &str) {
//    println!("{info}: {}", std::any::type_name::<T>());
//}
