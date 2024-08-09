mod cli;
mod core;
mod crypto;
mod network;

use clap::Parser;
use core::blockchain::Blockchain;
use std::error::Error;

use crypto::keypair::Pkcs8V15Pem;
use ed25519_dalek::{
    ed25519::signature::SignerMut,
    pkcs8::{spki::der::pem::LineEnding, EncodePublicKey},
};
use libp2p::{futures::*, swarm::SwarmEvent, Multiaddr};

#[async_std::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args = cli::Args::parse();
    //let mut keypair = crypto::keypair::generate_keypair();
    //
    //let message = "hellooooo".as_bytes();
    //let signature = keypair.signing_key.sign(message);
    //
    //let blockchain = Blockchain::new();

    let mut swarm = network::p2p::launch::get_swarm().unwrap();
    println!("{args:?}");
    swarm
        .listen_on(
            format!("/ip4/{}/tcp/{}", args.listen_ip, args.port)
                .parse()
                .unwrap(),
        )
        .unwrap();

    let remote = format!(
        "/ip4/{}/tcp/{}",
        args.peer_ip.unwrap_or(cli::DEFAULT_LISTEN_IP.to_string()),
        args.peer_port
            .unwrap_or(cli::DEFAULT_LISTEN_PORT.to_string())
    );
    let _ = swarm.dial(remote.parse::<Multiaddr>().unwrap());
    println!("Dialed {remote}");

    loop {
        match swarm.select_next_some().await {
            SwarmEvent::NewListenAddr { address, .. } => println!("Listening on {address:?}"),
            SwarmEvent::Behaviour(event) => println!("{event:?}"),
            x => println!("{:?}", x),
        }
    }

    //println!(
    //    "keypair:\npublic: {:?} len: {}bytes\nsecret: {:?}\nsignature: {:?}\nblockchain: {:?}",
    //    keypair
    //        .verifying_key
    //        .to_public_key_pem(LineEnding::CRLF)
    //        .unwrap(),
    //    keypair.verifying_key.to_bytes().len(),
    //    keypair.signing_key.to_pem().unwrap(),
    //    signature,
    //    blockchain
    //);
    Ok(())
}
