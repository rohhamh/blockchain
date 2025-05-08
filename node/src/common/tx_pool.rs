use std::hash::Hash;
use std::collections::HashMap;

use libcore::primitives::{self, Transaction};

pub struct IndexedVector<K, V> {
    vec: Vec<V>,
    index: HashMap<K, usize>,
    key_func: Box<dyn Fn(&V) -> K + Send>,
}

impl<K: Eq + Hash, V> IndexedVector<K, V> {
    pub fn new(key_func: Box<dyn Fn(&V) -> K + Send>) -> Self {
        let inner_vec = vec![];
        Self {
            vec: inner_vec,
            index: HashMap::new(),
            key_func,
        }
    }

    pub fn push(&mut self, value: V) {
        let key = (self.key_func)(&value);
        self.vec.push(value);
        self.index.entry(key).insert_entry(self.vec.len() - 1);
    }

    pub fn delete(&mut self, k: K) {
        let maybe_idx = self.index.get(&k);
        if let Some(idx) = maybe_idx {
            // TODO: use swap_remove
            self.vec.remove(*idx);
            self.index.remove(&k);
        }
    }

    pub fn get(&self, k: K) -> Option<&V> {
        let idx = self.index.get(&k);
        idx.map(|index| &self.vec[*index])
    }

    pub fn get_mut(&mut self, k: K) -> Option<&mut V> {
        let idx = self.index.get(&k);
        idx.map(|index| &mut self.vec[*index])
    }
}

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

#[cfg(test)]
mod test {
    use libcore::primitives::{self, Transaction, TxData, Version};
    use primitive_types::U256;

    use crate::common::tx_pool::TxPool;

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
