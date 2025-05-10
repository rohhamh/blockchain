use std::hash::Hash;
use std::collections::HashMap;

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
