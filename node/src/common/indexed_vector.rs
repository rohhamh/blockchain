use std::collections::HashMap;
use std::hash::Hash;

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
        self.index.insert(key, self.vec.len() - 1);
    }

    pub fn delete(&mut self, k: K) {
        if let Some(idx_to_remove) = self.index.get(&k).copied() {
            self.vec.swap_remove(idx_to_remove);
            self.index.remove(&k);

            if idx_to_remove < self.vec.len() {
                let moved_element = &self.vec[idx_to_remove];
                let moved_element_key = (self.key_func)(moved_element);
                self.index.insert(moved_element_key, idx_to_remove);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq, Clone)]
    struct TestItem {
        id: u32,
        data: String,
    }

    fn key_func(item: &TestItem) -> u32 {
        item.id
    }

    #[test]
    fn test_push_and_get() {
        let mut indexed_vec = IndexedVector::new(Box::new(key_func));
        let item1 = TestItem {
            id: 1,
            data: "one".to_string(),
        };
        indexed_vec.push(item1.clone());

        assert_eq!(indexed_vec.get(1), Some(&item1));
        assert_eq!(indexed_vec.get(2), None);
    }

    #[test]
    fn test_delete_simple() {
        let mut indexed_vec = IndexedVector::new(Box::new(key_func));
        let item1 = TestItem {
            id: 1,
            data: "one".to_string(),
        };
        indexed_vec.push(item1.clone());
        indexed_vec.delete(1);
        assert_eq!(indexed_vec.get(1), None);
    }

    #[test]
    fn test_delete_and_get_bug_scenario() {
        let mut indexed_vec = IndexedVector::new(Box::new(key_func));
        let item1 = TestItem {
            id: 1,
            data: "one".to_string(),
        };
        let item2 = TestItem {
            id: 2,
            data: "two".to_string(),
        };
        let item3 = TestItem {
            id: 3,
            data: "three".to_string(),
        };

        indexed_vec.push(item1.clone());
        indexed_vec.push(item2.clone());
        indexed_vec.push(item3.clone());

        // Delete the middle element
        indexed_vec.delete(2);

        // The vector should now be [item1, item3]
        // The index for item3 should be updated to 1
        assert_eq!(indexed_vec.get(1), Some(&item1));
        assert_eq!(indexed_vec.get(3), Some(&item3));
        assert_eq!(indexed_vec.get(2), None);
        assert_eq!(indexed_vec.vec.len(), 2);
    }

    #[test]
    fn test_delete_first_element() {
        let mut indexed_vec = IndexedVector::new(Box::new(key_func));
        let item1 = TestItem {
            id: 1,
            data: "one".to_string(),
        };
        let item2 = TestItem {
            id: 2,
            data: "two".to_string(),
        };
        let item3 = TestItem {
            id: 3,
            data: "three".to_string(),
        };

        indexed_vec.push(item1.clone());
        indexed_vec.push(item2.clone());
        indexed_vec.push(item3.clone());

        // Delete the first element
        indexed_vec.delete(1);

        // The vector should now be [item3, item2]
        assert_eq!(indexed_vec.get(2), Some(&item2));
        assert_eq!(indexed_vec.get(3), Some(&item3));
        assert_eq!(indexed_vec.get(1), None);
        assert_eq!(indexed_vec.vec.len(), 2);
    }

    #[test]
    fn test_delete_last_element() {
        let mut indexed_vec = IndexedVector::new(Box::new(key_func));
        let item1 = TestItem {
            id: 1,
            data: "one".to_string(),
        };
        let item2 = TestItem {
            id: 2,
            data: "two".to_string(),
        };
        let item3 = TestItem {
            id: 3,
            data: "three".to_string(),
        };

        indexed_vec.push(item1.clone());
        indexed_vec.push(item2.clone());
        indexed_vec.push(item3.clone());

        // Delete the last element
        indexed_vec.delete(3);

        assert_eq!(indexed_vec.get(1), Some(&item1));
        assert_eq!(indexed_vec.get(2), Some(&item2));
        assert_eq!(indexed_vec.get(3), None);
        assert_eq!(indexed_vec.vec.len(), 2);
    }

    #[test]
    fn test_get_mut() {
        let mut indexed_vec = IndexedVector::new(Box::new(key_func));
        let item1 = TestItem {
            id: 1,
            data: "one".to_string(),
        };
        indexed_vec.push(item1.clone());

        let new_item_data = "new one".to_string();
        if let Some(item) = indexed_vec.get_mut(1) {
            item.data = new_item_data.clone();
        }

        let expected_item = TestItem {
            id: 1,
            data: new_item_data,
        };
        assert_eq!(indexed_vec.get(1), Some(&expected_item));
    }
}
