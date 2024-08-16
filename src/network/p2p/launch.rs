use libp2p::{
    core::ConnectedPoint,
    gossipsub::{self, ValidationMode},
    mdns,
    swarm::{NetworkBehaviour, SwarmEvent},
    Swarm,
};
use std::{
    error::Error,
    hash::{DefaultHasher, Hash, Hasher},
    time::Duration,
};
use tokio::io;

#[derive(NetworkBehaviour)]
pub struct Behaviour {
    pub gossipsub: gossipsub::Behaviour,
    pub mdns: mdns::tokio::Behaviour,
}

pub fn get_swarm() -> Result<Swarm<Behaviour>, Box<dyn Error>> {
    let swarm = libp2p::SwarmBuilder::with_new_identity()
        .with_async_std()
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

            let mdns =
                mdns::tokio::Behaviour::new(mdns::Config::default(), key.public().to_peer_id())?;
            Ok(Behaviour { gossipsub, mdns })
        })?
        .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(60)))
        .build();

    Ok(swarm)
}

pub fn set_topic(
    swarm: &mut Swarm<Behaviour>,
    topic: &str,
) -> Result<gossipsub::IdentTopic, Box<dyn std::error::Error>> {
    let topic = gossipsub::IdentTopic::new(topic);
    swarm.behaviour_mut().gossipsub.subscribe(&topic)?;
    Ok(topic)
}

pub fn event_handler(swarm: &mut Swarm<Behaviour>, event: SwarmEvent<BehaviourEvent>) {
    match event {
        SwarmEvent::NewListenAddr { address, .. } => println!("Listening on {address:?}"),
        SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns::Event::Discovered(list))) => {
            for (peer_id, _multiaddr) in list {
                println!("mDNS discovered a new peer: {peer_id}");
                swarm.behaviour_mut().gossipsub.add_explicit_peer(&peer_id);
            }
        }
        SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns::Event::Expired(list))) => {
            for (peer_id, _multiaddr) in list {
                println!("mDNS discover peer has expired: {peer_id}");
                swarm
                    .behaviour_mut()
                    .gossipsub
                    .remove_explicit_peer(&peer_id);
            }
        }
        SwarmEvent::Behaviour(BehaviourEvent::Gossipsub(gossipsub::Event::Message {
            propagation_source: peer_id,
            message_id: id,
            message,
        })) => {
            println!(
                "Got message: '{}' with id: {id} from peer: {peer_id}",
                String::from_utf8_lossy(&message.data),
            )
        }
        SwarmEvent::IncomingConnection {
            connection_id: _,
            local_addr: _,
            send_back_addr,
        } => println!("Incoming Connection from {send_back_addr}"),
        SwarmEvent::ConnectionClosed {
            peer_id: _,
            connection_id: _,
            endpoint:
                ConnectedPoint::Dialer {
                    address,
                    role_override: _,
                },
            num_established: _,
            cause: _,
        } => println!("ConnectionClosed from {address}",),
        SwarmEvent::ConnectionEstablished {
            peer_id,
            connection_id,
            endpoint:
                ConnectedPoint::Dialer {
                    address,
                    role_override,
                },
            num_established,
            concurrent_dial_errors,
            established_in,
        } => println!("ConnectionEstablished from {address}"),
        SwarmEvent::Behaviour(event) => println!("behaviour event: {event:?}"),
        x => println!("Unknown event!! {:?}", x),
    }
}
