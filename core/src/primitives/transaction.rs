use std::hash::Hash as HashTrait;

use crate::{common::get_next_witnesses, crypto::keypair::Keypair};

use super::{AccountChain, AccountRow, Hash};
use crate::common::{deserialize_vec_option, serialize_vec_option};
use anyhow::bail;
use ed25519_dalek::{ed25519::signature::SignerMut, Signature, SigningKey, VerifyingKey};
use primitive_types::{U256, U512};
use serde::{Deserialize, Serialize};
use sha3::{Digest, Sha3_256};

// TODO: this doesn't seem alright
pub trait VecMerkleHash: IntoIterator<Item = Transaction> + Clone {
    fn get_merkle_root(&self) -> Hash {
        let mut hasher = Sha3_256::new();
        self.clone().into_iter().for_each(|trx| {
            hasher = hasher
                .clone()
                .chain_update(trx.clone().serialize().unwrap());
        });
        let hash: [u8; 32] = hasher.clone().finalize().into();
        hash.into()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
pub enum Version {
    One,
}

#[derive(Debug, Clone, Serialize, Deserialize, HashTrait, Ord, PartialOrd, Eq, PartialEq)]
pub struct TxData {
    pub version: Version,
    pub nonce: u128,
    pub amount: i128,
    pub recipient: U256,
    #[serde(
        serialize_with = "serialize_vec_option",
        deserialize_with = "deserialize_vec_option"
    )]
    pub data: Option<Vec<u8>>,
}

impl TxData {
    pub fn new(
        version: Version,
        nonce: u128,
        amount: i128,
        recipient: U256,
        data: Option<Vec<u8>>,
    ) -> Self {
        TxData {
            version,
            nonce,
            amount,
            recipient,
            data,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Eq)]
pub struct Transaction {
    pub inner: TxData,
    pub hash: Option<Hash>,
    pub sender: Option<U256>,
    pub signature: Option<U512>,
    pub witness_signatures: Vec<U512>,
    pub currency: String,
}

impl VecMerkleHash for Vec<Transaction> {}

impl Ord for Transaction {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.inner.amount.cmp(&other.inner.amount)
    }
}

impl PartialOrd for Transaction {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Transaction {
    fn eq(&self, other: &Self) -> bool {
        self.inner == other.inner
            && self.hash == other.hash
            && self.signature == other.signature
            && self.sender == other.sender
    }
}

impl Transaction {
    pub fn new(
        inner: TxData,
        hash: Option<Hash>,
        signature: Option<U512>,
        sender: Option<U256>,
        witness_signatures: Vec<U512>,
        currency: String,
    ) -> Self {
        Transaction {
            inner,
            hash,
            signature,
            sender,
            witness_signatures,
            currency,
        }
    }

    pub fn new_with_tx_data(inner: TxData) -> Transaction {
        Transaction {
            inner,
            hash: None,
            signature: None,
            sender: None,
            witness_signatures: Default::default(),
            currency: "default".to_string(),
        }
    }

    pub fn sign(&self, key: &mut SigningKey) -> anyhow::Result<[u8; 64]> {
        let inner = crate::encode::serialize(&self.inner)?;
        let signature = key.sign(&inner).to_bytes();
        Ok(signature)
    }

    pub fn sign_as_witness(&mut self, key: &mut SigningKey) -> anyhow::Result<[u8; 64]> {
        let inner = crate::encode::serialize(&self.inner)?;
        let signature = key.sign(&inner).to_bytes();
        self.witness_signatures.push(signature.into());
        Ok(signature)
    }

    pub fn sign_as_sender(&mut self, key: &mut SigningKey) -> anyhow::Result<[u8; 64]> {
        let inner = crate::encode::serialize(&self.inner)?;
        let signature = key.sign(&inner).to_bytes();
        self.signature = Some(signature.into());
        Ok(signature)
    }

    pub fn sign_and_set_sender(&mut self, keypair: &mut Keypair) -> anyhow::Result<[u8; 64]> {
        let inner = crate::encode::serialize(&self.inner)?;
        let signature = keypair.signing_key.sign(&inner).to_bytes();
        self.signature = Some(signature.into());
        let verifying_key: &[u8; 32] = &keypair.signing_key.verifying_key().to_bytes();
        self.sender = Some(verifying_key.into());
        Ok(signature)
    }

    pub fn add_witness_signature(&mut self, signature: U512) {
        self.witness_signatures.push(signature);
    }

    fn serialize(&self) -> anyhow::Result<Vec<u8>> {
        Ok(crate::encode::serialize(&self.inner)?)
    }

    pub fn hash(&mut self) -> anyhow::Result<Hash> {
        let hash: [u8; 32] = Sha3_256::new()
            .chain_update(Transaction::serialize(self).unwrap())
            .finalize()
            .into();
        self.hash = Some(hash.into());
        Ok(hash.into())
    }

    // TODO: double check verification logic
    pub fn verify(
        &self,
        account_chain: &AccountChain,
        sender_trx_chain: Option<&TrxChain>,
    ) -> anyhow::Result<()> {
        if self.sender.is_none() {
            bail!("No sender");
        }
        if self.signature.is_none() {
            bail!("No signature");
        }
        if sender_trx_chain.is_none() {
            bail!("sender's transaction chain not available");
        }
        let sender_trx_chain = sender_trx_chain.unwrap();

        let Some(last_trx) = sender_trx_chain.get_last() else {
            bail!("empty trx chain");
        };
        let seed = last_trx.hash.clone().unwrap().low_u64();

        let Some(last_account) = account_chain.accounts().last() else {
            bail!("empty account chain");
        };
        let range = (0..=last_account.id_in_group).collect::<Vec<_>>();
        // FIXME: account chain might change by the time this verification happens,
        // basically it should use the account_chain up to the time transaction was created
        let witnesses = get_next_witnesses(account_chain, seed, 1, range)?;
        let valid = self.verify_witness_signatures(witnesses).is_ok();
        if !valid {
            bail!("invalid witness signature");
        }

        let inner = crate::encode::serialize(&self.inner)?;
        let verifying_key = VerifyingKey::from_bytes(&self.sender.unwrap().into())?;
        let signature: [u8; 64] = self.signature.unwrap().into();
        verifying_key.verify_strict(inner.as_slice(), &signature.into())?;
        if self.inner.amount > sender_trx_chain.get_balance() {
            bail!("insufficient sender balance");
        };
        Ok(())
    }

    pub fn verify_before_sign(&self, sender_trx_chain: Option<&TrxChain>) -> anyhow::Result<()> {
        if self.sender.is_none() {
            bail!("No sender");
        }
        if self.signature.is_none() {
            bail!("No signature");
        }
        if sender_trx_chain.is_none() {
            bail!("sender's transaction chain not available");
        }

        let inner = crate::encode::serialize(&self.inner)?;
        let verifying_key = VerifyingKey::from_bytes(&self.sender.unwrap().into())?;
        let signature: [u8; 64] = self.signature.unwrap().into();
        verifying_key.verify_strict(inner.as_slice(), &signature.into())?;
        if self.inner.amount > sender_trx_chain.unwrap().get_balance() {
            bail!("insufficient sender balance");
        };
        Ok(())
    }

    pub fn verify_witness_signatures(&self, witnesss: Vec<&AccountRow>) -> anyhow::Result<()> {
        // TODO: calculate correct len
        if self.witness_signatures.is_empty() {
            bail!("no witnesses have verified the transaction")
        }
        let signed_data = crate::encode::serialize(&self.inner)?;
        let ok = self
            .witness_signatures
            .iter()
            .zip(witnesss)
            .any(|(sig, w)| {
                let mut signature_bytes = [0; 64];
                sig.to_big_endian(&mut signature_bytes);
                let signature = Signature::from_bytes(&signature_bytes);
                w.verifying_key()
                    .verify_strict(&signed_data, &signature)
                    .is_ok()
            });
        if !ok {
            bail!("bad signature for transaction")
        }
        Ok(())
    }
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct TrxChain {
    pub chain: Vec<Transaction>,
}

impl TrxChain {
    pub fn new(chain: Vec<Transaction>) -> Self {
        Self { chain }
    }

    pub fn push(&mut self, trx: Transaction) {
        self.chain.push(trx);
    }

    pub fn get_last(&self) -> Option<&Transaction> {
        self.chain.last()
    }

    // FIXME: is i128 enough?
    // calculate actual balance instead of summing amounts of sent transactions

    /// Finds the last transaction that was sent out and sums all transactions up until that point
    /// This means that any incoming transactions that are not followed by an outgoing one will be
    /// ignored. This is done to ensure consistency.
    pub fn get_balance(&self) -> i128 {
        // let last_outgoing_trx_idx = self.chain.iter().rposition(|r| r.inner.amount > 0);
        // let last_outgoing_trx_idx = match last_outgoing_trx_idx {
        //     Some(idx) => idx,
        //     None => return 0,
        // };
        // self.chain[..last_outgoing_trx_idx + 1].iter().map(|r| r.inner.amount).sum()
        -self.chain.iter().map(|r| r.inner.amount).sum::<i128>()
    }
}
