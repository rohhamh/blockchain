pub mod api;
pub mod bootstrap;
pub mod cli;
pub mod common;
pub mod event_loop;
pub mod network;
pub mod trx_pool;

use bootstrap::bootstrap;
use clap::Parser;
use libcore::primitives::{self, MultiTransaction};
use std::sync::Arc;
use tokio::sync::{
    mpsc::{Receiver, Sender},
    Mutex,
};
use tracing_appender::non_blocking;
use tracing_bunyan_formatter::{BunyanFormattingLayer, JsonStorageLayer};
use tracing_log::LogTracer;
use tracing_subscriber::{layer::SubscriberExt, EnvFilter, Registry};

struct NodeContext {
    pub blockchain: Arc<Mutex<libcore::primitives::blockchain::Blockchain>>,
    pub keypair: libcore::crypto::keypair::Keypair,
    pub api_channels: (Sender<api::types::Data>, Receiver<api::types::Data>),
    pub trx_pool_channels: (
        Sender<primitives::MultiTransaction>,
        Receiver<MultiTransaction>,
    ),
    pub swarm: network::p2p::Swarm,
    pub net: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    LogTracer::init().expect("Failed to set logger");
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(tracing::Level::INFO.as_str()));
    let (non_blocking_stdout, _stdout_guard) = non_blocking(std::io::stdout());
    //let formatting_layer =
    BunyanFormattingLayer::new("blockchain".into(), non_blocking_stdout.clone());
    let subscriber = Registry::default()
        .with(env_filter)
        .with(JsonStorageLayer)
        // .with(formatting_layer);
        .with(tracing_subscriber::fmt::Layer::new().with_writer(non_blocking_stdout));
    tracing::subscriber::set_global_default(subscriber).expect("Failed to set subscriber");
    bootstrap(cli::Args::parse()).await?;
    Ok(())
}
