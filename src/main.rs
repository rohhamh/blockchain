pub mod cli;
pub mod core;
pub mod crypto;
pub mod network;
pub mod node;

use clap::Parser;
use node::node::bootstrap;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args = cli::Args::parse();
    println!("{args:?}");
    bootstrap(
        args.listen_ip,
        args.port,
    ).await?;
    Ok(())
}
