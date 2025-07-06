use std::sync::Arc;

use anyhow::bail;
use libcore::{
    crypto::keypair::Keypair,
    primitives::{Blockchain, MultiTransaction},
};
use primitive_types::U256;
use tokio::sync::{broadcast, mpsc::Receiver, Mutex};

use crate::common::indexed_vector::IndexedVector;

pub struct MultiTrxPool(IndexedVector<U256, MultiTransaction>);

impl MultiTrxPool {
    pub fn new() -> MultiTrxPool {
        MultiTrxPool(IndexedVector::new(Box::new(
            |tx: &MultiTransaction| -> U256 { tx.id },
        )))
    }

    pub fn push(&mut self, multi_trx: MultiTransaction) {
        self.0.push(multi_trx)
    }

    pub fn delete(&mut self, id: U256) {
        self.0.delete(id);
    }

    pub fn get(&self, id: U256) -> Option<&MultiTransaction> {
        self.0.get(id)
    }

    pub fn get_mut(&mut self, id: U256) -> Option<&mut MultiTransaction> {
        self.0.get_mut(id)
    }
}

impl Default for MultiTrxPool {
    fn default() -> Self {
        Self::new()
    }
}

pub async fn run_tx_pool(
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
            continue;
        }
        let recvd_mtrx = data.unwrap();

        let Some(pool_mtrx) = trx_pool.get(recvd_mtrx.id) else {
            tracing::debug!("adding new transaction to pool");
            trx_pool.push(recvd_mtrx);
            continue;
        };
        let updated_mtrxs: Result<Vec<_>, _> = recvd_mtrx
            .trxs
            .iter()
            .zip(pool_mtrx.trxs.iter())
            .map(|(recvd_trx, ptrx)| {
                let mut updated_tx = ptrx.clone();

                if recvd_trx.witness_signatures.is_empty() {
                    tracing::debug!("faulty signature for received trx: {recvd_trx:?}");
                    bail!("bad trx")
                };

                // TODO: it is assumed that the last one will be the newest signature, is that ok?
                let sig = recvd_trx.witness_signatures.last().unwrap();
                // TODO: we shouldn't add it before making sure the sender is among the witnesses
                updated_tx.add_witness_signature(*sig);
                Ok(updated_tx)
            })
            .collect();

        if let Err(_e) = updated_mtrxs {
            continue;
        }

        let pubkey = keypair.clone().u256_pubkey();

        let bc = blockchain.lock().await;
        let account_chain = bc.get_account_chain().clone();
        let ledger = bc.get_ledger();
        let our_chain = ledger.get_transactions(pubkey);
        let updated_mtrx = MultiTransaction::new(&updated_mtrxs.unwrap());
        if let Err(e) = updated_mtrx.verify(&account_chain, our_chain) {
            tracing::debug!("transaction not yet verified: {e}");
            trx_pool.push(updated_mtrx.clone());
        } else {
            tracing::debug!("transaction verified, broadcasting");
            let broadcast_result = broadcast.send(updated_mtrx.clone());
            // TODO: what if it's not ok?
            if broadcast_result.is_ok() {
                trx_pool.delete(updated_mtrx.id);
            }
        }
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
        assert!(pool.get(U256::zero()).is_none());
        let hash: primitives::Hash = U256::from(1).into();
        let mtrx = Transaction::new(
            TrxData::new(Version::One, 0, 0, 0.into(), Default::default(), None, None),
            Some(hash.clone()),
            None,
            None,
            Default::default(),
            "default".into(),
            Default::default(),
        )
        .into_multi_transaction();
        pool.push(mtrx.clone());
        assert!(pool.get(mtrx.id).is_some());
    }
}
