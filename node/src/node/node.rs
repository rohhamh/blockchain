use std::error::Error;

use libcore::types::transaction::Transaction;
use libp2p::futures::StreamExt;
use tokio::{select, sync::mpsc};

use crate::messages::handle_incoming;
use crate::{api, cli, network};
use libcore::{crypto::keypair, types::blockchain::Blockchain};

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let mut keypair = keypair::generate_keypair();

    println!(
        "keypair {:?}",
        bs58::encode(keypair.verifying_key).into_string()
    );

    let _blockchain = Blockchain::new();

    let (tx, mut rx) = mpsc::channel(32);

    let mut swarm = network::p2p::Swarm::new(&mut keypair)?;
    let topic = swarm.subscribe_to_topic(&args.network)?;

    swarm
        .listen_on(
            format!("/ip4/{}/tcp/{}", args.listen_address, args.port)
                .parse()
                .expect("swarm failed to parse given host and port"),
        )
        .expect("swarm failed to listen with given host and port");

    let endpoint = format!("{}:{}", args.http_listen_address, args.http_listen_port);
    let listener = tokio::net::TcpListener::bind(endpoint.clone())
        .await
        .expect("http-server failed to listen on given host and port");
    println!("HTTP server listening on {}", endpoint);

    let mut http_server = tokio::spawn(api::http::start(listener, tx));

    loop {
        select! {
            event = swarm.select_next_some() => swarm.handle_event(event),
            msg = rx.recv() => if let Some(message) = msg {
                handle_incoming(message, &mut keypair, |data| {
                    let _ = swarm.publish(&topic, data);
                })
            },
            res = &mut http_server => {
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
