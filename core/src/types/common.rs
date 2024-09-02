use std::ops::{Deref, DerefMut};

use primitive_types::U256;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, std::hash::Hash, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
pub struct Hash(pub [u8; 32]);

impl Deref for Hash {
    type Target = [u8; 32];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Hash {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl From<[u8; 32]> for super::common::Hash {
    fn from(val: [u8; 32]) -> Self {
        Hash(val)
    }
}

impl From<Hash> for U256 {
    fn from(val: Hash) -> Self {
        val.0.into()
    }
}

impl AsRef<[u8]> for super::common::Hash {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
