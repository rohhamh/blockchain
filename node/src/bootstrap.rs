use std::{collections::BinaryHeap, error::Error, sync::Arc};

use libp2p::futures::StreamExt;
use tokio::{
    select,
    sync::{
        mpsc::{self, Sender},
        Mutex,
    },
    task::JoinHandle,
};

use crate::{common, api, cli, event_loop, network, NodeContext};
use libcore::{
    crypto::keypair::Keypair,
    encode::serialize,
    primitives::{Blockchain, PublishMessage, Transaction, Trx},
};

impl NodeContext {
    fn new(
        net: String,
        txpool_tx: Sender<Transaction>,
        keypair: Keypair,
    ) -> Result<Self, Box<dyn Error>> {
        let blockchain = Arc::new(Mutex::new(Blockchain::new()));

        Ok(Self {
            blockchain: blockchain.clone(),
            keypair: keypair.clone(),
            api_channels: mpsc::channel(32),
            swarm: network::p2p::Swarm::new(
                net.clone().as_str(),
                keypair,
                txpool_tx,
                blockchain.clone(),
            )?,
            net,
            txpool: Arc::new(Mutex::new(BinaryHeap::new())),
        })
    }

    fn setup_swarm(&mut self, listen_address: String, port: String) -> Result<(), Box<dyn Error>> {
        self.swarm.subscribe_to_topic(&self.net)?;
        self.swarm
            .listen_on(format!("/ip4/{}/tcp/{}", listen_address, port).parse()?)?;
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
            .expect("http-server failed to bind to given host and port");
        tracing::info!("HTTP server listening on {}", endpoint);

        tokio::spawn(api::http::start(
            listener,
            self.api_channels.0.clone(),
            self.blockchain.clone(),
        ))
    }
}

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let (txpool_tx, _txpool_rx) = mpsc::channel::<Transaction>(32);

    let mut node = NodeContext::new(args.network, txpool_tx.clone(), common::get_keypair(args.data_dir)?)?;

    let _ = node.setup_swarm(args.listen_address, args.port);

    let mut http_server = node
        .setup_http_client(args.http_listen_address, args.http_listen_port)
        .await;

    let mut api_rx = node.api_channels.1;
    let mut startup_evloop = event_loop::StartupEventLoop::new(
        &mut node.swarm,
        node.net.clone(),
        node.blockchain.clone(),
        node.keypair.clone(),
    );
    startup_evloop.initiate_node().await?;
    tracing::info!("startup event loop finished, starting main loop");
    loop {
        select! {
            event = node.swarm.select_next_some() => node.swarm.handle_event(event).await,
            msg = api_rx.recv() => if let Some(message) = msg {
                let result: Result<(), Box<dyn Error + Send + Sync>> = match message.command {
                    api::Command::MakeTransaction(api_trx) => {
                        if api_trx.recipient.len() != 32 {
                            return Err("invalid recipient address".into())
                        }
                        let mut tx = Transaction::new(api_trx.into(), None, None, None);
                        if let Err(error) = tx.sign_and_update_and_set_sender(&mut node.keypair) {
                            return Err(Box::from(error.to_string()))
                        }
                        if let Err(error) = tx.hash() { return Err(Box::from(error.to_string())) }
                        let to_publish = match serialize(&PublishMessage::Transaction(tx.clone())) {
                            Ok(val) => val,
                            Err(err) => { return Err(err) },
                        };
                        let _ = txpool_tx.send(tx.clone()).await;
                        let mut blockchain = node.blockchain.clone().lock_owned().await;
                        let ledger = blockchain.get_ledger_mut();
                        let trxs = ledger.get_transactions(node.keypair.verifying_key.to_bytes().into());
                        let trx = Trx {
                            sender: tx.sender.unwrap(),
                            recipient: tx.inner.recipient,
                            amount: tx.inner.amount,
                            sender_signature: tx.signature.unwrap(),
                            // FIXME: get actual witness signature
                            witness_signature: tx.signature.unwrap(),
                            currency: "default".to_string()
                        };
                        trxs.push(trx);
                        match node.swarm.publish(&node.net, &to_publish) {
                            Ok(_) => Ok(()),
                            Err(err) => {
                                tracing::info!("Unhandled publish error {}", err);
                                Ok(())
                            },
                        }
                    },
                };
                let _ = message.rsp.send(result);
            },
            server_result = &mut http_server => {
                match server_result {
                    Ok(_) => tracing::info!("Graceful exit of HTTP server"),
                    Err(e) => panic!("HTTP server panic {e:?}"),
                }
                break;
            },
        }
    }
    Err("App exited".into())
}
