pub mod api;
pub mod bootstrap;
pub mod cli;
pub mod mine;
pub mod network;

use bootstrap::bootstrap;
use clap::Parser;
use std::{collections::BinaryHeap, error::Error, sync::Arc};
use tokio::sync::{
    mpsc::{Receiver, Sender},
    Mutex,
};

struct NodeContext {
    blockchain: Arc<Mutex<libcore::primitives::blockchain::Blockchain>>,
    keypair: libcore::crypto::keypair::Keypair,
    api_channels: (Sender<api::types::Data>, Receiver<api::types::Data>),
    swarm: network::p2p::Swarm,
    net: String,
    txpool: Arc<Mutex<BinaryHeap<libcore::primitives::transaction::Transaction>>>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt::init();
    bootstrap(cli::Args::parse()).await?;
    Ok(())
}
