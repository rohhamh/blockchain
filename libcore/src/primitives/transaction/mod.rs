pub mod trx_data;
use std::time::{SystemTime, UNIX_EPOCH};

pub use trx_data::*;

pub mod trx_chain;
pub use trx_chain::*;

pub mod multi_transaction;
pub use multi_transaction::*;

use crate::{common::get_next_witnesses, crypto::keypair::Keypair};

use super::{AccountChain, AccountRow, Hash, PublicKey};
use anyhow::{bail, ensure, Result};
use ed25519_dalek::{ed25519::signature::SignerMut, Signature, SigningKey, VerifyingKey};
use primitive_types::{U256, U512};
use serde::{Deserialize, Serialize};
use sha3::{Digest, Sha3_256};

#[derive(Default, Debug, Clone, Serialize, Deserialize, Ord, PartialOrd, Eq, PartialEq)]
pub enum Kind {
    #[default]
    Payment,
    Fee,
    Reward,
}

#[derive(Debug, Clone, Serialize, Deserialize, Eq)]
pub struct Transaction {
    pub inner: TrxData,
    pub hash: Option<Hash>,
    pub sender: Option<U256>,
    pub signature: Option<U512>,
    pub witness_signatures: Vec<U512>,
    pub currency: String,
    pub kind: Kind,
}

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

struct Transactions(Vec<Transaction>);

impl Transactions {
    fn hash(&self) -> Vec<u8> {
        let mut state = Sha3_256::new();
        for t in self.0.iter() {
            state.update(
                t.hash
                    .clone()
                    .expect("expected older transactions in chain to contain hash"),
            );
        }

        let hash = state.finalize();
        hash.to_vec()
    }
}

impl Transaction {
    pub fn new(
        inner: TrxData,
        hash: Option<Hash>,
        signature: Option<U512>,
        sender: Option<U256>,
        witness_signatures: Vec<U512>,
        currency: String,
        kind: Kind,
    ) -> Self {
        Transaction {
            inner,
            hash,
            sender,
            signature,
            witness_signatures,
            currency,
            kind,
        }
    }

    pub fn new_with_tx_data(inner: TrxData) -> Transaction {
        Transaction {
            inner,
            hash: None,
            signature: None,
            sender: None,
            witness_signatures: Default::default(),
            currency: "default".to_string(),
            kind: Default::default(),
        }
    }

    // TODO: test it
    // TODO: update the chain with the sorted values?
    /// Updates self.inner.prev_trx by hashing together all the hashes of transactions
    /// received between this and the last outgoing one, or just the last outgoing one
    /// depending on whether there are incoming transactions before this one
    pub fn set_prev(&mut self, self_chain: &TrxChain) {
        let Ok(v) = self_chain.get_unverified_incoming_trxs(None) else {
            panic!("didn't expect error to occurr when calling get_unverified_incoming_trxs")
        };
        let Some(unverified_trxs) = v else {
            let prev = self_chain.get_prev(self.clone()).unwrap();
            if let Some(t) = prev {
                self.inner.prev_trx = Some(PrevTrx(
                    *t.hash
                        .expect("expected previous transaction to contain hash"),
                ));
            }
            return;
        };

        let mut trxs = Transactions(unverified_trxs);
        trxs.0.sort_by_key(|t| t.inner.timestamp.0);
        let hash = trxs.hash();
        self.inner.prev_trx = Some(PrevTrx(hash.as_slice().into()));
    }

    pub fn sign_inner(&self, key: &mut SigningKey) -> Result<[u8; 64]> {
        let inner = crate::encode::serialize(&self.inner)?;
        let signature = key.sign(&inner).to_bytes();
        Ok(signature)
    }

    pub fn sign_as_witness(&mut self, key: &mut SigningKey) -> Result<[u8; 64]> {
        let signature = self.sign_inner(key)?;
        self.witness_signatures.push(signature.into());
        Ok(signature)
    }

    pub fn sign_as_sender(&mut self, key: &mut SigningKey) -> Result<[u8; 64]> {
        let signature = self.sign_inner(key)?;
        self.signature = Some(signature.into());
        Ok(signature)
    }

    pub fn sign_and_set_sender(&mut self, key: &mut SigningKey) -> Result<[u8; 64]> {
        let signature = self.sign_as_sender(key)?;
        let verifying_key: &[u8; 32] = &key.verifying_key().to_bytes();
        self.sender = Some(verifying_key.into());
        Ok(signature)
    }

    pub fn add_witness_signature(&mut self, signature: U512) {
        self.witness_signatures.push(signature);
    }

    fn serialize(&self) -> Result<Vec<u8>> {
        Ok(crate::encode::serialize(&self.inner)?)
    }

    pub fn hash(&mut self) -> Result<Hash> {
        let hash: [u8; 32] = Sha3_256::new()
            .chain_update(Transaction::serialize(self).unwrap())
            .finalize()
            .into();
        self.hash = Some(hash.into());
        Ok(hash.into())
    }

    // TODO: double check verification logic
    // TODO: This must receive the chain up to the point the transaction has been made, because it
    // affects whether the same next_witnesses will be chosen
    pub fn verify(
        &self,
        account_chain: &AccountChain,
        sender_trx_chain: Option<&TrxChain>,
    ) -> Result<()> {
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

        let accounts = account_chain.accounts();
        let Some(last_account) = accounts.last() else {
            bail!("empty account chain");
        };

        let seed = last_trx.hash.clone().unwrap().low_u64();
        let range = (0..=last_account.id_in_group).collect::<Vec<_>>();
        let witnesses = get_next_witnesses(account_chain, seed, 1, range, sender_trx_chain.owner)?;
        match self.kind {
            Kind::Payment => {
                if sender_trx_chain.owner != self.sender.unwrap() {
                    bail!("invalid sender")
                }
            }
            Kind::Fee => {
                if sender_trx_chain.owner != self.sender.unwrap() {
                    bail!("invalid sender")
                }

                if self.inner.recipient != [0u8; 1][..].into() {
                    bail!("bad recipient for fee transaction")
                }
            }
            Kind::Reward => {
                if !witnesses
                    .iter()
                    .any(|w| self.inner.recipient == w.public_key)
                {
                    bail!("bad recipient for reward transaction")
                }
                if self.sender.unwrap() != [0u8; 1][..].into() {
                    bail!("bad sender for reward transaction")
                }
            }
        }

        self.verify_prev_hash(sender_trx_chain)?;

        let inner = crate::encode::serialize(&self.inner)?;
        let verifying_key = match self.kind {
            Kind::Payment | Kind::Fee => VerifyingKey::from_bytes(&self.sender.unwrap().into())?,
            Kind::Reward => VerifyingKey::from_bytes(&sender_trx_chain.owner.into())?,
        };
        let signature: [u8; 64] = self.signature.unwrap().into();
        verifying_key.verify_strict(inner.as_slice(), &signature.into())?;

        // FIXME: account chain might change by the time this verification happens,
        // basically it should use the account_chain up to the time transaction was created
        let valid = self
            .verify_witness_signatures(witnesses.iter().collect())
            .map_err(|e| tracing::error!("error verifying witness signature: {e}"))
            .is_ok();
        if !valid {
            bail!("invalid witnesses signature");
        }

        if self.inner.amount > sender_trx_chain.get_balance() {
            bail!("insufficient sender balance");
        };

        Ok(())
    }

    /// Verifies that the hash of the previous transaction is correctly set
    fn verify_prev_hash(&self, sender_chain: &TrxChain) -> Result<()> {
        let unverified_trxs = match sender_chain.get_unverified_incoming_trxs(Some(self)) {
            Ok(v) => v,
            Err(err) => bail!("error getting unverified trxs: {}", err),
        };
        if unverified_trxs.is_none() {
            let prev_by_chain = sender_chain.get_prev(self.clone())?;
            if self.inner.prev_trx.is_none() {
                ensure!(
                    prev_by_chain.is_none(),
                    "expected previous transaction hash, but it's empty"
                );
            }
            let prev = self.inner.prev_trx.clone().unwrap();
            let prev_by_chain_hash = prev_by_chain.unwrap().hash.unwrap();
            ensure!(
                prev.0 == prev_by_chain_hash.0,
                "bad previous transaction hash"
            );
        } else {
            return self.verify_unverified_incoming_trxs(unverified_trxs);
        }

        Ok(())
    }

    fn verify_unverified_incoming_trxs(
        &self,
        unverified_trxs: Option<Vec<Transaction>>,
    ) -> Result<()> {
        // NOTE: this isn't well thought out or well tested, subject to change
        if self.kind != Kind::Payment {
            return Ok(());
        }
        match unverified_trxs {
            Some(v) => {
                let Some(sender_prev_trx_hash) = self.inner.prev_trx.clone() else {
                    bail!("sender must hash prev incoming trxs")
                };

                let mut trxs = Transactions(v);
                trxs.0.sort_by_key(|t| t.inner.timestamp.0);

                ensure!(
                    sender_prev_trx_hash.0 == trxs.hash().as_slice().into(),
                    "bad prev incoming trxs hash"
                );
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_micros();
                ensure!(
                    trxs.0.iter().all(|t| t.inner.timestamp.0 < now),
                    "bad timestamp for transaction"
                );
            }
            None => {
                if self.inner.prev_trx.is_some() {
                    bail!(
                        "no incoming trxs exist on chain but the sender has provided hash for them"
                    )
                }
            }
        }
        Ok(())
    }

    // TODO: must also sort and verify the incoming transactions between this and the previous
    // outgoing one
    pub fn witness_verify_before_sign(&self, sender_trx_chain: Option<&TrxChain>) -> Result<()> {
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
        let verifying_key = match self.kind {
            Kind::Payment | Kind::Fee => VerifyingKey::from_bytes(&self.sender.unwrap().into())?,
            Kind::Reward => VerifyingKey::from_bytes(&sender_trx_chain.unwrap().owner.into())?,
        };
        let signature: [u8; 64] = self.signature.unwrap().into();
        verifying_key.verify_strict(inner.as_slice(), &signature.into())?;
        if self.inner.amount > sender_trx_chain.unwrap().get_balance() {
            bail!("insufficient sender balance");
        };
        Ok(())
    }

    pub fn verify_witness_signatures(&self, witnesss: Vec<&AccountRow>) -> Result<()> {
        tracing::trace!("at verify_witness_signatures");
        // TODO: check len according to the required len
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
                    .map_err(|e| tracing::debug!("bad signauture: witness: {w:?}, error: {e}"))
                    .is_ok()
            });
        if !ok {
            bail!("bad signature for transaction")
        }
        Ok(())
    }

    pub fn into_multi_transaction(self) -> MultiTransaction {
        MultiTransaction::new(&vec![self])
    }

    pub fn into_trx_with_fee_and_rewards(
        self,
        keypair: &mut Keypair,
        witness_addrs: &[PublicKey],
    ) -> Result<MultiTransaction> {
        let fee_trx = self.get_fee_trx(keypair)?;
        let reward_trxs = self.get_reward_trxs(witness_addrs, keypair)?;
        let trxs = [vec![self, fee_trx], reward_trxs].concat();
        Ok(MultiTransaction::new(&trxs))
    }

    pub fn get_fee_trx(&self, keypair: &mut Keypair) -> Result<Transaction> {
        let inner = TrxData::new(
            self.inner.version.clone(),
            self.inner.nonce,
            1,
            U256::zero(),
            Default::default(),
            None,
            vec![].into(),
        );
        let mut fee_trx = Transaction {
            inner,
            hash: None,
            sender: self.sender,
            signature: None,
            witness_signatures: vec![],
            currency: "default".to_string(),
            kind: Kind::Fee,
        };

        fee_trx.sign_and_set_sender(&mut keypair.signing_key)?;
        fee_trx.hash()?;
        Ok(fee_trx)
    }

    pub fn get_reward_trxs(
        &self,
        reward_receivers: &[PublicKey],
        keypair: &mut Keypair,
    ) -> Result<Vec<Transaction>> {
        reward_receivers
            .iter()
            .map(|r| {
                let amount = 1;
                let recipient = *r;
                let inner = TrxData::new(
                    self.inner.version.clone(),
                    self.inner.nonce,
                    amount,
                    recipient,
                    Default::default(),
                    None,
                    vec![].into(),
                );
                let sender = Some(U256::zero());
                let mut reward = Transaction::new(
                    inner,
                    None,
                    None,
                    sender,
                    vec![],
                    "default".to_string(),
                    Kind::Reward,
                );
                reward.hash()?;
                reward.sign_as_sender(&mut keypair.signing_key)?;
                Ok(reward)
            })
            .collect()
    }
}
