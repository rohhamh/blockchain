use std::error::Error;

use libp2p::{futures::StreamExt, swarm::SwarmEvent, Multiaddr};
use tokio::{
    io::{self, AsyncBufReadExt},
    select,
};

use crate::{core::blockchain::Blockchain, crypto::keypair, network};

pub async fn bootstrap(
    listen_ip: String,
    listen_port: String,
    peer_ip: String,
    peer_port: String,
) -> Result<(), Box<dyn Error>> {
    let keypair = keypair::generate_keypair();

    let blockchain = Blockchain::new();

    let mut swarm = network::p2p::launch::get_swarm().unwrap();
    let topic = network::p2p::launch::set_topic(&mut swarm, "test-net")?;
    swarm
        .listen_on(
            format!("/ip4/{}/tcp/{}", listen_ip, listen_port)
                .parse()
                .unwrap(),
        )
        .unwrap();

    let mut stdin = io::BufReader::new(io::stdin()).lines();

    loop {
        select! {
            Ok(Some(line)) = stdin.next_line() => {
                if let Err(e) = swarm
                    .behaviour_mut().gossipsub
                    .publish(topic.clone(), line.as_bytes()) {
                    println!("Publish error: {e:?}");
                }
            }
            event = swarm.select_next_some() => network::p2p::launch::event_handler(&mut swarm, event)
        }
    }
}
