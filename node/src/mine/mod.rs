use std::collections::BinaryHeap;

use libcore::types::transaction::Transaction;

pub async fn mine<T>(rx: T, txpool: &mut BinaryHeap<Transaction>) {
    todo!();
}
