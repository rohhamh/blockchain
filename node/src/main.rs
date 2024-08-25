pub mod api;
pub mod bootstrap;
pub mod cli;
pub mod network;
pub mod mine;

use bootstrap::bootstrap;
use clap::Parser;
use std::error::Error;
use tokio::sync::mpsc::{Receiver, Sender};

struct NodeContext {
    blockchain: libcore::types::blockchain::Blockchain,
    keypair: libcore::crypto::keypair::Keypair,
    api_channels: (Sender<api::types::Data>, Receiver<api::types::Data>),
    swarm: network::p2p::Swarm,
    net: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt::init();
    bootstrap(cli::Args::parse()).await?;
    Ok(())
}
