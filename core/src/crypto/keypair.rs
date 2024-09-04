use rand;

use ed25519_dalek::{pkcs8::spki::der::pem, SigningKey};
pub use ed25519_dalek::VerifyingKey;
pub use ed25519_dalek::ed25519::signature::SignerMut as Signature;

// TODO: Keep only the signing_key?
#[derive(Debug, Clone)]
pub struct Keypair {
    pub signing_key: SigningKey,
    pub verifying_key: VerifyingKey,
}

impl Keypair {
    pub fn from_bytes(bytes: [u8; 32]) -> Keypair {
        let key = SigningKey::from_bytes(&bytes);
        Keypair {
            signing_key: key.clone(),
            verifying_key: key.verifying_key()
        }
    }
}

pub fn generate_keypair() -> Keypair {
    let signing = &SigningKey::generate(&mut rand::rngs::OsRng);
    Keypair {
        signing_key: signing.clone(),
        verifying_key: VerifyingKey::from(signing),
    }
}

pub trait Pkcs8V15Pem {
    fn to_pem(&self) -> Result<String, pem::Error>;
}

impl Pkcs8V15Pem for SigningKey {
    fn to_pem(&self) -> Result<String, pem::Error> {
        let mut data =
            hex::decode("30:2e:02:01:00:30:05:06:03:2b:65:70:04:22:04:20".replace(":", ""))
                .unwrap();
        data.append(&mut self.to_bytes().to_vec());
        pem::encode_string("PRIVATE KEY", pem::LineEnding::LF, &data)
    }
}
