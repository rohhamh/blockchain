use std::fs;
use std::sync::Arc;

use anyhow::{bail, Result};
use tokio::{
    sync::{
        broadcast,
        mpsc::{self, Receiver},
        Mutex,
    },
    task::JoinHandle,
};

use crate::{
    api, cli,
    common::{self, tx_pool::TxPool},
    event_loop,
    network::{self, p2p::SwarmConfig},
    NodeContext,
};
use libcore::{
    crypto::keypair::Keypair,
    primitives::{Blockchain, Transaction},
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
            tx_pool_channels: mpsc::channel(32),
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

    let (pool_tx, pool_rx) = node.tx_pool_channels;
    let (pool_btx, pool_brx) = broadcast::channel::<Transaction>(32);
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

async fn tx_pool_operation(
    mut pool_rx: Receiver<Transaction>,
    broadcast: broadcast::Sender<Transaction>,
    keypair: Keypair,
    blockchain: Arc<Mutex<Blockchain>>,
) {
    let mut tx_pool = TxPool::new();
    tracing::info!("transaction pool initialized");
    loop {
        let data = pool_rx.recv().await;
        if data.is_none() {
            tracing::error!("pool rx sender is gone");
            return;
        }
        let tx = data.unwrap();
        if let Some(tx) = tx_pool.get(tx.clone().hash.unwrap()) {
            let pubkey = keypair.clone().u256_pubkey();

            let bc = blockchain.lock().await;
            let account_chain = bc.get_account_chain().clone();
            let ledger = bc.get_ledger();
            let our_chain = ledger.get_transactions(pubkey);
            if let Err(e) = tx.verify(&account_chain, our_chain) {
                tracing::debug!("transaction not yet verified: {e}")
            } else {
                tracing::debug!("transaction verified, broadcasting");
                let broadcast_result = broadcast.send(tx.clone());
                if broadcast_result.is_ok() {
                    tx_pool.delete(tx.clone().hash.unwrap());
                }
            }
        } else {
            tracing::debug!("adding new transaction to pool");
            tx_pool.push(tx);
        }
    }
}
