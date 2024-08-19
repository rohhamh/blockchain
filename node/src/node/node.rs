use std::error::Error;

use libp2p::futures::StreamExt;
use tokio::{select, sync::mpsc};

use crate::messages::handle_incoming;
use crate::{api, cli, network};
use libcore::{blockchain::Blockchain, crypto::keypair};

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let keypair = keypair::generate_keypair();

    println!("keypair {:?}", bs58::encode(keypair.verifying_key).into_string());

    let blockchain = Blockchain::new();

    let (tx, mut rx) = mpsc::channel(32);

    let mut swarm = network::p2p::Swarm::new()?;
    swarm.subscribe_to_topic("test-net")?;

    swarm
        .listen_on(
            format!("/ip4/{}/tcp/{}", args.listen_ip, args.port)
                .parse()
                .unwrap(),
        )
        .unwrap();

    let mut http_handle = tokio::spawn(async { api::http::start("0", "31003", tx).await });

    loop {
        select! {
            event = swarm.select_next_some() => swarm.handle_event(event),
            msg = rx.recv() => if let Some(message) = msg { handle_incoming(message) },
            res = &mut http_handle => {
                match res {
                    Ok(_) => println!("Graceful exit of HTTP server"),
                    Err(e) => panic!("HTTP server panic {e:?}"),
                }
                break;
            }
        }
    }
    Err("App exited".into())
}
