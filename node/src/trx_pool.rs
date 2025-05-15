use std::sync::Arc;

use libcore::{
    crypto::keypair::Keypair,
    primitives::{self, Blockchain, Transaction},
};
use tokio::sync::{broadcast, mpsc::Receiver, Mutex};

use crate::common::indexed_vector::IndexedVector;

pub struct TxPool(IndexedVector<primitives::Hash, Transaction>);

impl TxPool {
    pub fn new() -> TxPool {
        TxPool(IndexedVector::new(Box::new(
            |tx: &Transaction| -> primitives::Hash { tx.hash.clone().unwrap() },
        )))
    }

    pub fn push(&mut self, tx: Transaction) {
        self.0.push(tx)
    }

    pub fn delete(&mut self, hash: primitives::Hash) {
        self.0.delete(hash);
    }

    pub fn get(&self, hash: primitives::Hash) -> Option<&Transaction> {
        self.0.get(hash)
    }

    pub fn get_mut(&mut self, hash: primitives::Hash) -> Option<&mut Transaction> {
        self.0.get_mut(hash)
    }
}

impl Default for TxPool {
    fn default() -> Self {
        Self::new()
    }
}

pub async fn tx_pool_operation(
    mut pool_rx: Receiver<Transaction>,
    broadcast: broadcast::Sender<Transaction>,
    keypair: Keypair,
    blockchain: Arc<Mutex<Blockchain>>,
) {
    let mut tx_pool = TxPool::new();
    tracing::info!("transaction pool initialized");
    loop {
        let data = pool_rx.recv().await;
        if data.is_none() {
            tracing::error!("pool rx sender is gone");
            return;
        }
        let tx = data.unwrap();
        if let Some(prev_tx) = tx_pool.get(tx.clone().hash.unwrap()) {
            let pubkey = keypair.clone().u256_pubkey();

            let bc = blockchain.lock().await;
            let account_chain = bc.get_account_chain().clone();
            let ledger = bc.get_ledger();
            let our_chain = ledger.get_transactions(pubkey);

            let mut updated_tx = prev_tx.clone();

            if tx.witness_signatures.is_empty() {
                tracing::debug!("faulty signature for received trx: {tx:?}");
                continue;
            };

            // TODO: it is assumed that the last one will be the newest signature, is that ok?
            let sig = tx.witness_signatures.last().unwrap();
            updated_tx.add_witness_signature(*sig);

            if let Err(e) = updated_tx.verify(&account_chain, our_chain) {
                tracing::debug!("transaction not yet verified: {e}");
                // TODO: we shouldn't add it before making sure the sender is among the witnesses
                tx_pool.push(updated_tx.clone());
            } else {
                tracing::debug!("transaction verified, broadcasting");
                let broadcast_result = broadcast.send(updated_tx.clone());
                if broadcast_result.is_ok() {
                    tx_pool.delete(updated_tx.clone().hash.unwrap());
                }
            }
        } else {
            tracing::debug!("adding new transaction to pool");
            tx_pool.push(tx);
        }
    }
}

#[cfg(test)]
mod test {
    use libcore::primitives::{self, Transaction, TxData, Version};
    use primitive_types::U256;
    use super::TxPool;

    #[test]
    fn test_tx_pool() {
        let mut pool = TxPool::new();
        assert_eq!(pool.get(U256::zero().into()), None);
        let hash: primitives::Hash = U256::from(1).into();
        let trx = Transaction::new(
            TxData::new(Version::One, 0, 0, 0.into(), None),
            Some(hash.clone()),
            None,
            None,
            Default::default(),
            "default".into(),
        );
        pool.push(trx.clone());
        assert_eq!(pool.get(hash), Some(&trx));
    }
}
