pub use dirs;
use impl_serde::serialize;
use serde::{Deserializer, Serializer};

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
