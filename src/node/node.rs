use std::error::Error;

use libp2p::futures::StreamExt;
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

    let mut swarm = network::p2p::launch::MySwarm::new()?;
    let topic = swarm.set_topic("test-net")?;
    swarm
        .0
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
                if let Err(e) = swarm.publish(&topic, line.as_bytes()) {
                    println!("Publish error: {e:?}");
                }
            }
            event = swarm.0.select_next_some() => swarm.handle_event(event)
        }
    }
}
