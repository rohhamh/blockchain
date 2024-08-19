pub mod cli;
pub mod network;
pub mod node;
pub mod api;
pub mod messages;

use clap::Parser;
use node::node::bootstrap;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt::init();
    bootstrap(cli::Args::parse()).await?;
    Ok(())
}
