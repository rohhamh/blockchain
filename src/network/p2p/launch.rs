use libp2p::ping;
use std::error::Error;
use tracing_subscriber;

pub fn get_swarm() -> Result<libp2p::Swarm<ping::Behaviour>, Box<dyn Error>> {
    let _ = tracing_subscriber::fmt();
    let swarm = libp2p::SwarmBuilder::with_new_identity()
        .with_async_std()
        .with_tcp(
            libp2p::tcp::Config::default(),
            libp2p::tls::Config::new,
            libp2p::yamux::Config::default,
        )?
        .with_behaviour(|_| ping::Behaviour::default())?
        .build();
    Ok(swarm)
}
