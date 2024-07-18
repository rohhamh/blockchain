pub mod core;
pub mod crypto;
pub mod p2p;

use core::blockchain::Blockchain;

use crypto::keypair::Pkcs8V15Pem;
use ed25519_dalek::{
    ed25519::signature::SignerMut,
    pkcs8::{spki::der::pem::LineEnding, EncodePublicKey},
};

fn main() {
    let mut keypair = crypto::keypair::generate_keypair();
    let message = "hellooooo".as_bytes();

    let signature = keypair.signing_key.try_sign(message).unwrap();
    let blockchain = Blockchain::new();

    println!(
        "keypair:\npublic: {:?} len: {}bytes\nsecret: {:?}\nsignature: {:?}\nblockchain: {:?}",
        keypair
            .verifying_key
            .to_public_key_pem(LineEnding::CRLF)
            .unwrap(),
        keypair.verifying_key.to_bytes().len(),
        keypair.signing_key.to_pem().unwrap(),
        signature,
        blockchain
    );
}
