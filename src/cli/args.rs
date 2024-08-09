use clap::Parser;

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
pub struct Args {
    #[arg(short, long, default_value_t = String::from(super::DEFAULT_LISTEN_IP))]
    pub listen_ip: String,
    #[arg(short, long, default_value_t = String::from(super::DEFAULT_LISTEN_PORT))]
    pub port: String,
    #[arg(long)]
    pub peer_ip: Option<String>,
    #[arg(long)]
    pub peer_port: Option<String>,
}
