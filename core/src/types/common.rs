use std::ops::{Deref, DerefMut};

use primitive_types::U256;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use impl_serde::serialize;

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
impl AsRef<[u8]> for super::common::Hash {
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

pub fn serialize_vec_option<S>(
    maybe_vec: &Option<Vec<u8>>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    if let Some(vec) = maybe_vec {
        serialize::serialize(vec, serializer)
    } else {
        serializer.serialize_none()
    }
}
pub fn deserialize_vec_option<'de, D>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error>
where
    D: Deserializer<'de>,
{
    match serialize::deserialize(deserializer) {
        Ok(val) => Ok(Some(val)),
        Err(err) => Err(err),
    }
}
