use std::error::Error;

use libp2p::futures::StreamExt;
use tokio::{
    io::{self, AsyncBufReadExt},
    select,
    sync::mpsc,
};

use crate::{api, cli, network};
use libcore::{blockchain::Blockchain, crypto::keypair};

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let keypair = keypair::generate_keypair();

    let blockchain = Blockchain::new();

    let (tx, mut rx) = mpsc::channel(32);

    let mut swarm = network::p2p::Swarm::new()?;
    let topic = swarm.subscribe_to_topic("test-net")?;
    swarm
        .listen_on(
            format!("/ip4/{}/tcp/{}", args.listen_ip, args.port)
                .parse()
                .unwrap(),
        )
        .unwrap();

    tokio::spawn(async { api::http::start("0", "31003", tx).await });

    let mut stdin = io::BufReader::new(io::stdin()).lines();

    loop {
        select! {
            Ok(Some(line)) = stdin.next_line() => {
                if let Err(e) = swarm.publish(&topic, line.as_bytes()) {
                    println!("Publish error: {e:?}");
                }
            }
            event = swarm.select_next_some() => swarm.handle_event(event),
            req = rx.recv() => println!("just got {req:?}!!")
        }
    }
}
