use std::error::Error;

use libp2p::futures::StreamExt;
use tokio::{select, sync::mpsc};

use crate::{api, cli, network};
use libcore::{
    crypto::keypair,
    encode::serialize,
    types::{blockchain::Blockchain, transaction, Message},
};

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let mut keypair = keypair::generate_keypair();

    println!(
        "keypair {:?}",
        bs58::encode(keypair.verifying_key).into_string()
    );

    let _blockchain = Blockchain::new();

    let (tx, mut api_rx) = mpsc::channel(32);

    let mut node = network::p2p::Swarm::new(&mut keypair)?;
    let topic = node.subscribe_to_topic(&args.network)?;

    node.listen_on(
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
            event = node.select_next_some() => node.handle_event(event),
            msg = api_rx.recv() => if let Some(message) = msg {
                let result = api::validate::validate_api_message(&message);
                if let Err(error) = result {
                    println!("invalid message {:?}", message);
                    let _ = message.message_channel.send(Err(error));
                    continue;
                }
                match message.message {
                    api::types::Message::MakeTransaction(api_tx) => {
                        let mut tx = transaction::Transaction::new(api_tx.into(), None, None, None);
                        if let Err(error) = tx.sign_and_update_and_set_sender(&mut keypair) {
                            let _ = message.message_channel.send(Err(Box::from(error.to_string())));
                            continue
                        }
                        if let Err(error) = tx.hash() {
                            let _ = message.message_channel.send(Err(Box::from(error.to_string())));
                            continue
                        }
                        let to_publish = match serialize(&Message::Transaction(tx)) {
                            Ok(val) => val,
                            Err(err) => {
                                let _ = message.message_channel.send(Err(err));
                                continue
                            },
                        };
                        let _ = node.publish(&topic, &to_publish);
                    },
                    api::types::Message::String(_) => todo!(),
                };
                let _ = message.message_channel.send(Ok(()));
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
