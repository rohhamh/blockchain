use libcore::common::dirs;
use std::path::Path;

use clap::Parser;

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
pub struct Args {
    #[arg(short, long, default_value_t = String::from(super::DEFAULT_LISTEN_ADDRESS))]
    pub listen_address: String,

    #[arg(short, long, default_value_t = String::from(super::DEFAULT_LISTEN_PORT))]
    pub port: String,

    #[arg(long, default_value_t = String::from(super::DEFAULT_HTTP_LISTEN_ADDRESS))]
    pub http_listen_address: String,

    #[arg(long, default_value_t = String::from(super::DEFAULT_HTTP_LISTEN_PORT))]
    pub http_listen_port: String,

    #[arg(long, default_value_t = String::from(super::DEFAULT_NETWORK))]
    pub network: String,

    #[arg(long, default_value_t = dirs::home_dir().unwrap_or(Path::new("/").to_path_buf()).join(".blockchain").to_string_lossy().to_string())]
    pub data_dir: String,

    #[arg(long, default_value_t = super::DEFAULT_WITH_KADEMLIA)]
    pub kademlia: bool,

    /// enable mdns
    #[arg(long, default_value_t = super::DEFAULT_WITH_MDNS)]
    pub mdns: bool,

    #[arg(long, default_values_t = super::DEFAULT_BOOTNODES.map(String::from).to_vec())]
    pub bootnodes: Vec<String>,

    #[arg(long)]
    /// The file to use as blockchain's initial state
    pub state_file: Option<String>,

    #[arg(long, default_value_t = super::DEFAULT_DISABLE_DB)]
    /// Disables blockchain's db, the blockchain will only be kept in memory
    pub memory_only: bool,
}
