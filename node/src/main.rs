pub mod cli;
pub mod network;
pub mod node;
pub mod api;

use clap::Parser;
use node::node::bootstrap;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt::init();

    let args = cli::Args::parse();
    bootstrap(
        args.listen_ip,
        args.port,
    ).await?;
    Ok(())
}
