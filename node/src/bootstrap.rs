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
    trx_pool::run_tx_pool,
    NodeContext,
};
use libcore::primitives::{Blockchain, MultiTransaction, Timestamp};

impl NodeContext {
    fn setup_swarm(&mut self, listen_address: String, port: String) -> anyhow::Result<()> {
        self.swarm.subscribe_to_topic(&self.net)?;
        self.swarm
            .listen_on(format!("/ip4/{listen_address}/tcp/{port}").parse()?)?;
        Ok(())
    }

    async fn setup_http_server(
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
    let keypair = common::get_keypair(&args.data_dir)?;
    let swarm_config = SwarmConfig {
        topic: &args.network,
        identity: keypair.clone(),
        mdns: args.mdns,
        kad: args.kademlia,
        bootnodes: args.bootnodes,
    };

    let mut blockchain: Blockchain = Blockchain::new();
    if !args.memory_only {
        blockchain = blockchain.with_storage(args.data_dir)?;
        if let Some(path) = &args.state_file {
            let blockchain_json = fs::read_to_string(path).expect("can't read state");
            let state_blockchain: Blockchain = serde_json::from_str(&blockchain_json)
                .expect("bad state file, could not parse blockchain from state file");
            blockchain = blockchain.add_blockchain(&state_blockchain);
        }
    } else if let Some(path) = args.state_file {
        let blockchain_json = fs::read_to_string(path).expect("can't read state");
        let state_blockchain: Blockchain = serde_json::from_str(&blockchain_json)
            .expect("bad state file, could not parse blockchain from state file");
        // blockchain = blockchain.add_blockchain(&state_blockchain);
        blockchain = state_blockchain
    }

    let blockchain = Arc::new(Mutex::new(blockchain));

    let mut node = NodeContext {
        blockchain,
        keypair: keypair.clone(),
        api_channels: mpsc::channel(32),
        trx_pool_channels: mpsc::channel(32),
        swarm: network::p2p::Swarm::new(swarm_config)?,
        net: args.network.to_string(),
    };

    let _ = node.setup_swarm(args.listen_address, args.port);

    let http_server = node
        .setup_http_server(args.http_listen_address, args.http_listen_port)
        .await;

    let (pool_tx, pool_rx) = node.trx_pool_channels;
    let (pool_btx, pool_brx) = broadcast::channel::<MultiTransaction>(32);
    let bc = node.blockchain.clone();
    tokio::spawn(async move { run_tx_pool(pool_rx, pool_btx, keypair.clone(), bc).await });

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
