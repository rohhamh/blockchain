use std::{collections::HashMap, sync::Arc};

use bincode::serialize;
use rocksdb::{DBWithThreadMode, SingleThreaded};
use serde::{Deserialize, Serialize};

use crate::{common::RocksDBPrefixes, rocksdb_make_key};

use super::{MultiTransaction, PublicKey, Transaction, TrxChain};

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger {
    pub ledger: HashMap<super::PublicKey, TrxChain>,

    #[serde(skip_serializing, skip_deserializing)]
    db: Option<Arc<DBWithThreadMode<SingleThreaded>>>,
}

impl Ledger {
    pub fn new() -> Ledger {
        Ledger {
            ledger: HashMap::new(),
            db: None,
        }
    }

    pub fn with_storage(mut self, db: Arc<DBWithThreadMode<SingleThreaded>>) -> Self {
        self.db = Some(db);
        self
    }

    fn db_trx_identity_prefix(public_key: PublicKey) -> Vec<u8> {
        let mut key = [0u8; 32];
        public_key.to_big_endian(&mut key);
        rocksdb_make_key!(RocksDBPrefixes::Transaction, &key)
    }

    fn db_trx_chain_item_key(public_key: PublicKey, trx_hash: String) -> Vec<u8> {
        let mut key = [0u8; 32];
        public_key.to_big_endian(&mut key);
        rocksdb_make_key!(RocksDBPrefixes::Transaction, &key, trx_hash.as_bytes())
    }

    fn db_trx_key_into_parts(key: Vec<u8>) -> [u8; 32] {
        let key_parts: Vec<_> = key.split(|b| *b == 0xFF).collect();
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&key_parts[1][..32]);
        bytes
    }

    pub fn get_transactions(&self, identity: super::PublicKey) -> Option<TrxChain> {
        if let Some(db) = self.db.as_ref() {
            let prefix = Self::db_trx_identity_prefix(identity);
            let iter = db.prefix_iterator(&prefix);
            let rows = iter
                .into_iter()
                .take_while(|r| {
                    let (k, _) = r.as_ref().expect("db iteration failure");
                    k.starts_with(&prefix)
                })
                .map(|r| r.unwrap());
            let trxs: Vec<_> = rows
                .map(|r| {
                    let (_, v) = r;
                    let trx: Transaction = bincode::deserialize(&v).expect("bad data in db");
                    trx
                })
                .collect();
            return Some(TrxChain {
                owner: identity,
                chain: trxs,
            });
        }
        self.ledger.get(&identity).cloned()
    }

    fn push_transaction(
        &mut self,
        identity: super::PublicKey,
        trx: Transaction,
    ) -> anyhow::Result<()> {
        if let Some(db) = self.db.as_ref() {
            let Some(ref hash) = trx.hash else {
                anyhow::bail!("can't save unhashed transactoins");
            };
            let key = Self::db_trx_chain_item_key(identity, hash.to_string());
            db.put(key, serialize(&trx)?)?;
            return Ok(());
        }
        self.ledger.entry(identity).or_default().push(trx);
        Ok(())
    }

    pub fn add_transactions(&mut self, mut trx: Transaction) -> anyhow::Result<()> {
        let sender = trx
            .sender
            .expect("tried adding trx without sender to ledger");
        let recipient = trx.inner.recipient;

        self.push_transaction(sender, trx.clone())?;

        trx.inner.amount *= -1;
        self.push_transaction(recipient, trx)?;
        Ok(())
    }

    pub fn add_from_multi_transaction(&mut self, mtrx: MultiTransaction) -> anyhow::Result<()> {
        for mut trx in mtrx.trxs {
            match trx.kind {
                super::Kind::Payment | super::Kind::Fee => self.add_transactions(trx)?,
                super::Kind::Reward => {
                    trx.inner.amount *= -1;
                    self.push_transaction(trx.inner.recipient, trx)?
                }
            }
        }
        Ok(())
    }

    pub fn contains_account(&self, identity: super::PublicKey) -> bool {
        if let Some(db) = self.db.as_ref() {
            return match db.get_pinned("trx".to_string() + &identity.to_string()) {
                Err(e) => {
                    tracing::error!("error fetching trx from db: {e}");
                    panic!("error fetching trx from db: {e}");
                }
                Ok(data) => data.is_some(),
            };
        }
        self.ledger.contains_key(&identity)
    }
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}
