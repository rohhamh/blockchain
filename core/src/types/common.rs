use std::ops::{Deref, DerefMut};

use hex::ToHex;
use primitive_types::U256;
use serde::{de::Visitor, Deserialize, Serialize};

#[derive(Debug, Clone, std::hash::Hash, Ord, PartialOrd, Eq, PartialEq)]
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

impl Serialize for Hash {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let hash = self.0;
        let hash_hex: String = hash.encode_hex();
        serializer.serialize_str(&hash_hex)
    }
}

struct HashVisitor;

impl<'de> Visitor<'de> for HashVisitor {
    type Value = Hash;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a 32 byte hex string")
    }

    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        let mut hash = [0u8; 32];
        match hex::decode_to_slice(v.as_bytes(), &mut hash) {
            Ok(_) => (),
            Err(err) => return Err(E::custom(err)),
        };
        Ok(hash.into())
    }
}

impl<'de> Deserialize<'de> for Hash {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_str(HashVisitor)
    }
}
