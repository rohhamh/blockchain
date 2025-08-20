use std::{collections::HashMap, sync::Arc};

use bincode::serialize;
use rocksdb::{DBWithThreadMode, SingleThreaded};
use serde::{Deserialize, Serialize};

use super::{MultiTransaction, Transaction, TrxChain};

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

    pub fn get_transactions(&self, identity: super::PublicKey) -> Option<TrxChain> {
        if let Some(db) = self.db.as_ref() {
            return match db.get("trx".to_string() + &identity.to_string()) {
                Err(e) => {
                    tracing::error!("error fetching trx from db: {e}");
                    panic!("error fetching trx from db: {e}");
                }
                Ok(data) => data.map(|d| {
                    bincode::deserialize::<TrxChain>(d.as_slice())
                        .expect("type does not match TrxChain")
                }),
            };
        }
        self.ledger.get(&identity).cloned()
    }

    fn push_transaction(
        &mut self,
        identity: super::PublicKey,
        trx: Transaction,
    ) -> anyhow::Result<()> {
        if let Some(db) = self.db.as_ref() {
            db.put("trx".to_string() + &identity.to_string(), serialize(&trx)?)?;
        }
        // TODO: we may not need to push into the memory ledger anymore with db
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
