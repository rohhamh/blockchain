use std::error::Error;

use libp2p::futures::StreamExt;
use tokio::{select, sync::mpsc, task::JoinHandle};

use crate::{api, cli, network, NodeContext};
use libcore::{
    crypto::keypair,
    encode::serialize,
    types::{blockchain::Blockchain, transaction, Message},
};

impl NodeContext {
    fn new(net: String) -> Result<Self, Box<dyn Error>> {
        let mut keypair = keypair::generate_keypair();
        Ok(Self {
            blockchain: Blockchain::new(),
            keypair: keypair.clone(),
            api_channels: mpsc::channel(32),
            swarm: network::p2p::Swarm::new(&mut keypair)?,
            net,
        })
    }

    fn setup_swarm(&mut self, listen_address: String, port: String) -> Result<(), Box<dyn Error>> {
        self.swarm.subscribe_to_topic(&self.net)?;
        self.swarm
            .listen_on(
                format!("/ip4/{}/tcp/{}", listen_address, port)
                    .parse()
                    .expect("swarm failed to parse given host and port"),
            )
            .expect("swarm failed to listen with given host and port");
        Ok(())
    }

    async fn setup_http_client(
        &mut self,
        http_listen_address: String,
        http_listen_port: String,
    ) -> JoinHandle<()> {
        let endpoint = format!("{}:{}", http_listen_address, http_listen_port);
        let listener = tokio::net::TcpListener::bind(endpoint.clone())
            .await
            .expect("http-server failed to listen on given host and port");
        println!("HTTP server listening on {}", endpoint);

        tokio::spawn(api::http::start(listener, self.api_channels.0.clone()))
    }
}

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let mut node = NodeContext::new(args.network)?;

    node.setup_swarm(args.listen_address, args.port)?;

    let mut http_server = node
        .setup_http_client(args.http_listen_address, args.http_listen_port)
        .await;

    let mut api_rx = node.api_channels.1;

    loop {
        select! {
            event = node.swarm.select_next_some() => node.swarm.handle_event(event),
            msg = api_rx.recv() => if let Some(message) = msg {
                let result = api::validate::validate_api_message(&message);
                if let Err(error) = result {
                    println!("invalid message {:?}", message);
                    let _ = message.message_channel.send(Err(error));
                    continue;
                }
                let result: Result<(), Box<dyn Error + Send + Sync>> = match message.message {
                    api::types::Message::MakeTransaction(api_tx) => {
                        let mut tx = transaction::Transaction::new(api_tx.into(), None, None, None);
                        if let Err(error) = tx.sign_and_update_and_set_sender(&mut node.keypair) {
                            return Err(Box::from(error.to_string()))
                        }
                        if let Err(error) = tx.hash() { return Err(Box::from(error.to_string())) }
                        let to_publish = match serialize(&Message::Transaction(tx)) {
                            Ok(val) => val,
                            Err(err) => { return Err(err) },
                        };
                        let _ = node.swarm.publish(&node.net, &to_publish);
                        Ok(())
                    },
                    api::types::Message::String(_) => todo!(),
                };
                let _ = message.message_channel.send(result);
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
