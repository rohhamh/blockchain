use std::sync::Arc;

use libcore::{
    crypto::keypair::Keypair,
    primitives::{self, Blockchain, MultiTransaction, Transaction},
};
use tokio::sync::{broadcast, mpsc::Receiver, Mutex};

use crate::common::indexed_vector::IndexedVector;

pub struct MultiTrxPool(IndexedVector<primitives::Hash, MultiTransaction>);

impl MultiTrxPool {
    pub fn new() -> MultiTrxPool {
        MultiTrxPool(IndexedVector::new(Box::new(
            |tx: &MultiTransaction| -> primitives::Hash { tx.id.into() },
        )))
    }

    pub fn push(&mut self, tx: MultiTransaction) {
        self.0.push(tx)
    }

    pub fn delete(&mut self, hash: primitives::Hash) {
        self.0.delete(hash);
    }

    pub fn get(&self, hash: primitives::Hash) -> Option<&MultiTransaction> {
        self.0.get(hash)
    }

    pub fn get_mut(&mut self, hash: primitives::Hash) -> Option<&mut MultiTransaction> {
        self.0.get_mut(hash)
    }
}

impl Default for MultiTrxPool {
    fn default() -> Self {
        Self::new()
    }
}

pub async fn tx_pool_operation(
    mut pool_rx: Receiver<MultiTransaction>,
    broadcast: broadcast::Sender<MultiTransaction>,
    keypair: Keypair,
    blockchain: Arc<Mutex<Blockchain>>,
) {
    let mut trx_pool = MultiTrxPool::new();
    tracing::info!("transaction pool initialized");
    loop {
        let data = pool_rx.recv().await;
        if data.is_none() {
            tracing::error!("pool rx sender is gone");
            return;
        }
        let mtrx = data.unwrap();
        mtrx.trxs.iter().map(|trx| async {
            if let Some(prev_trx) = trx_pool.get(trx.clone().hash.unwrap()) {
                let pubkey = keypair.clone().u256_pubkey();

                let bc = blockchain.lock().await;
                let account_chain = bc.get_account_chain().clone();
                let ledger = bc.get_ledger();
                let our_chain = ledger.get_transactions(pubkey);

                let mut updated_tx = prev_trx.clone();

                if trx.witness_signatures.is_empty() {
                    tracing::debug!("faulty signature for received trx: {trx:?}");
                    return
                };

                // TODO: it is assumed that the last one will be the newest signature, is that ok?
                let sig = trx.witness_signatures.last().unwrap();
                // TODO: we shouldn't add it before making sure the sender is among the witnesses
                updated_tx.add_witness_signature(*sig);

                if let Err(e) = updated_tx.verify(&account_chain, our_chain) {
                    tracing::debug!("transaction not yet verified: {e}");
                    trx_pool.push(updated_tx.clone());
                } else {
                    tracing::debug!("transaction verified, broadcasting");
                    let broadcast_result = broadcast.send(updated_tx.clone());
                    // TODO: what if it's not ok?
                    if broadcast_result.is_ok() {
                        trx_pool.delete(updated_tx.clone().hash.unwrap());
                    }
                }
            } else {
                tracing::debug!("adding new transaction to pool");
                trx_pool.push(trx);
            }
        });
    }
}

#[cfg(test)]
mod test {
    use super::MultiTrxPool;
    use libcore::primitives::{self, Transaction, TrxData, Version};
    use primitive_types::U256;

    #[test]
    fn test_tx_pool() {
        let mut pool = MultiTrxPool::new();
        assert_eq!(pool.get(U256::zero().into()), None);
        let hash: primitives::Hash = U256::from(1).into();
        let trx = Transaction::new(
            TrxData::new(Version::One, 0, 0, 0.into(), None),
            Some(hash.clone()),
            None,
            None,
            Default::default(),
            "default".into(),
            Default::default(),
        );
        pool.push(trx.clone());
        assert_eq!(pool.get(hash), Some(&trx));
    }
}
