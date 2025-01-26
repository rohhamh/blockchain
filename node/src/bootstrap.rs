use std::{error::Error, sync::Arc};

use tokio::{
    sync::{
        mpsc::{self, Sender},
        Mutex,
    },
    task::JoinHandle,
};

use crate::{common, api, cli, event_loop, network, NodeContext};
use libcore::{
    crypto::keypair::Keypair,
    primitives::{Blockchain, Transaction},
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

    let http_server = node
        .setup_http_client(args.http_listen_address, args.http_listen_port)
        .await;

    let api_rx = node.api_channels.1;
    let mut startup_evloop = event_loop::StartupEventLoop::new(
        &mut node.swarm,
        node.net.clone(),
        node.blockchain.clone(),
        node.keypair.clone(),
    );
    startup_evloop.initiate_node().await?;
    tracing::info!("startup event loop finished, starting main loop");
    let _ = startup_evloop.run(api_rx, txpool_tx, http_server).await;
    Err("App exited".into())
}
