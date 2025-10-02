use std::collections::HashSet;

use anyhow::{bail, Result};
pub use dirs;
use impl_serde::serialize;
use rand::{rngs::StdRng, seq::IteratorRandom, SeedableRng};
use rocksdb::MultiThreaded;
use serde::{Deserializer, Serializer};

use crate::primitives::{AccountChain, AccountRow, PublicKey};

pub type RocksDB = rocksdb::DBWithThreadMode<MultiThreaded>;

pub enum RocksDBPrefixes {
    Account = 0x01,
    AccountGroup = 0x02,
    Transaction = 0x03,
}

impl RocksDBPrefixes {
    pub fn as_byte(self) -> u8 {
        self as u8
    }
}

#[macro_export]
macro_rules! rocksdb_make_key {
    ($p:expr $(, $d:expr)* $(,)?) => {
        {
            #[allow(unused_mut)]
            let mut cap = 1;
            $(
                cap += $d.len();
            )*
            let mut key = Vec::with_capacity(cap);
            key.push($p.as_byte());
            $(
                key.push(0xFF);
                key.extend_from_slice($d);
            )*
            key
        }
    };
}

// FIXME: it failed in mtrx with None for fee and reward data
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

pub fn get_next_witnesses(
    chain: &AccountChain,
    seed: u64,
    witnesses: u32,
    mut range: Vec<u64>,
    trx_sender: PublicKey,
) -> Result<Vec<AccountRow>> {
    // dbg!(format!(
    //     "going to choose {witnesses} witnesses among {range:?} excluding {}",
    //     serde_json::to_string(&trx_sender).unwrap(),
    // ));
    let mut r = StdRng::seed_from_u64(seed);

    if let Some(row) = chain.get_account_row(&trx_sender)? {
        // TODO: do not unwrap?
        range.remove(row.id_in_group.try_into().unwrap());
    }

    if range.is_empty() {
        bail!("range empty after removing the sender")
    }

    let account_rows: Vec<AccountRow> = (0..witnesses)
        .map(|_| {
            let id = range.iter().choose(&mut r).unwrap().to_owned();
            tracing::debug!("range: {:?}", range);
            range = range.clone().into_iter().filter(|idx| *idx != id).collect();
            id
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .map(|id| chain.get_account_row_by_group_and_group_id(0, id).unwrap())
        .collect();

    // dbg!(format!(
    //     "chose {} as witnesses",
    //     serde_json::to_string(&account_rows).unwrap()
    // ));
    Ok(account_rows)
}
