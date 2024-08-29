use std::collections::BinaryHeap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use libcore::types::{
    block::{self, Block},
    blockchain::Blockchain,
    transaction::Transaction,
};
use tokio::sync::mpsc::Receiver;

pub async fn mine(
    blockchain: Arc<Blockchain>,
    mut rx: Receiver<Transaction>,
    txpool: Arc<Mutex<BinaryHeap<Transaction>>>,
) {
    let i: u128 = 0;
    loop {
        let mut pool = txpool.lock().unwrap();
        if let Ok(tx) = rx.try_recv() {
            pool.push(tx);
        }
        let txs = pool.peek();
        let block_header = block::Header::new(
            [0; 32],
            blockchain.get_latest_block().header.hash,
            [0; 32],
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_micros(),
            blockchain.get_difficulty(),
            i,
        );
        let block = Block::new(block_header.clone(), txs);
    }
}
