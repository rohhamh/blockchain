use std::{fs, sync::Arc};

use anyhow::{bail, Result};
use tokio::{
    sync::{broadcast, mpsc, Mutex},
    task::JoinHandle,
};

use crate::{
    api, cli,
    common::{self},
    event_loop,
    network::{self, p2p::SwarmConfig},
    trx_pool::tx_pool_operation,
    NodeContext,
};
use libcore::{
    crypto::keypair::Keypair,
    primitives::{Blockchain, MultiTransaction},
};

impl NodeContext {
    fn new(net: &str, keypair: Keypair, config: network::p2p::SwarmConfig) -> Result<Self> {
        let blockchain = fs::read_to_string("./state.json").expect("can't read state");
        let blockchain: Blockchain = serde_json::from_str(&blockchain).expect("unable to convert");
        let blockchain = Arc::new(Mutex::new(blockchain));

        Ok(Self {
            blockchain: blockchain.clone(),
            keypair: keypair.clone(),
            api_channels: mpsc::channel(32),
            trx_pool_channels: mpsc::channel(32),
            swarm: network::p2p::Swarm::new(config)?,
            net: net.to_string(),
        })
    }

    fn setup_swarm(&mut self, listen_address: String, port: String) -> anyhow::Result<()> {
        self.swarm.subscribe_to_topic(&self.net)?;
        self.swarm
            .listen_on(format!("/ip4/{listen_address}/tcp/{port}").parse()?)?;
        Ok(())
    }

    async fn setup_http_client(
        &mut self,
        http_listen_address: String,
        http_listen_port: String,
    ) -> JoinHandle<()> {
        let endpoint = format!("{http_listen_address}:{http_listen_port}");
        let listener = tokio::net::TcpListener::bind(endpoint.clone())
            .await
            .expect("http-server failed to bind to given host and port");
        tracing::info!("HTTP server listening on {endpoint}");

        tokio::spawn(api::http::start(
            listener,
            self.api_channels.0.clone(),
            self.blockchain.clone(),
        ))
    }
}

pub async fn bootstrap(args: cli::Args) -> Result<()> {
    let keypair = common::get_keypair(args.data_dir)?;
    let swarm_config = SwarmConfig {
        topic: &args.network,
        identity: keypair.clone(),
        mdns: args.mdns,
        kad: args.kademlia,
        bootnodes: args.bootnodes,
    };
    let mut node = NodeContext::new(&args.network, keypair.clone(), swarm_config)?;

    let _ = node.setup_swarm(args.listen_address, args.port);

    let http_server = node
        .setup_http_client(args.http_listen_address, args.http_listen_port)
        .await;

    let (pool_tx, pool_rx) = node.trx_pool_channels;
    let (pool_btx, pool_brx) = broadcast::channel::<MultiTransaction>(32);
    let bc = node.blockchain.clone();
    tokio::spawn(async move { tx_pool_operation(pool_rx, pool_btx, keypair.clone(), bc).await });

    let api_rx = node.api_channels.1;
    let mut evloop = event_loop::EventLoop::new(
        &mut node.swarm,
        node.net,
        node.blockchain,
        node.keypair,
        pool_tx,
        pool_brx,
    );
    evloop.initiate_node().await?;
    tracing::info!("startup event loop finished, starting main loop");
    let _ = evloop.run(api_rx, http_server).await;
    bail!("App exited")
}
