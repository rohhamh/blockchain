use std::collections::BinaryHeap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

use libcore::crypto::hash::{Digest, Sha3_256};
use libcore::primitives::{
    block::{self, Block},
    blockchain::Blockchain,
    transaction::{Transaction, VecMerkleHash},
};

use primitive_types::U256;
use tokio::sync::mpsc::{Receiver, Sender};

pub async fn mine(
    blockchain: Arc<Mutex<Blockchain>>,
    mut txpool_rx: Receiver<Transaction>,
    announcer: Sender<Block>,
    txpool: Arc<Mutex<BinaryHeap<Transaction>>>,
) {
    // TODO: check optimal capacity
    let buffer = &mut Vec::with_capacity(20);
    loop {
        let mut pool = txpool.lock().await;
        if pool.len() == 0 {
            if let Some(trx) = txpool_rx.recv().await {
                pool.push(trx);
            }
        } else if let Ok(trx) = txpool_rx.try_recv() {
            pool.push(trx);
        }
        while buffer.len() < 20 {
            if let Some(trx) = pool.pop() {
                buffer.push(trx)
            } else {
                break;
            }
        }

        // FIX: release blockchain lock in each loop
        let mut blockchain = blockchain.lock().await;
        let parent_hash: [u8; 32] = blockchain.get_latest_block().header.hash.clone().into();
        for i in 0..u128::MAX {
            let merkle_root_hash: [u8; 32] = buffer.get_merkle_root().into();
            let to_be_mined = [
                &i.to_be_bytes()[..],
                &parent_hash[..],
                &merkle_root_hash[..],
            ]
            .concat();
            let hash: [u8; 32] = Sha3_256::new().chain_update(to_be_mined).finalize().into();
            if U256::from(hash) > blockchain.get_difficulty() {
                continue;
            }

            let block_header = block::Header::new(
                hash.into(),
                parent_hash.into(),
                merkle_root_hash.into(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_micros(),
                blockchain.get_difficulty(),
                i,
            );
            let mined_block = Block::new(block_header.clone(), buffer.clone().to_vec());
            let _ = blockchain.push_block(mined_block.clone());
            buffer.clear();
            tracing::info!(
                "Mined {:?} after {} tries",
                mined_block.header.hash.clone(),
                mined_block.header.nonce
            );
            let _ = announcer.send(mined_block).await;
            break;
        }
        buffer.iter_mut().for_each(|trx| pool.push(trx.clone()))
    }
}
