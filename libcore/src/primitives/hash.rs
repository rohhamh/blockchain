use std::ops::{Deref, DerefMut};

use primitive_types::U256;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, std::hash::Hash, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
#[repr(transparent)]
pub struct Hash(pub U256);

impl Deref for Hash {
    type Target = U256;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Hash {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl From<Hash> for U256 {
    fn from(val: Hash) -> Self {
        val.0
    }
}

// WARN: Might be wrong
impl AsRef<[u8]> for super::hash::Hash {
    fn as_ref(&self) -> &[u8] {
        let ptr = self.0.as_ref() as *const [u64] as *const u8;
        unsafe { std::slice::from_raw_parts(ptr, 32) }
    }
}

impl From<U256> for Hash {
    fn from(val: U256) -> Self {
        Hash(val)
    }
}

impl From<[u8; 32]> for Hash {
    fn from(value: [u8; 32]) -> Self {
        Hash(value.into())
    }
}

impl From<Hash> for [u8; 32] {
    fn from(value: Hash) -> Self {
        value.0.into()
    }
}
