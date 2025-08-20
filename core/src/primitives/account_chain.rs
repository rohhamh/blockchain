use std::{
    collections::{hash_map, HashMap},
    sync::Arc,
};

use anyhow::{bail, Result};
use bincode::{deserialize, serialize};
use libp2p::{identity::ed25519, PeerId};
use primitive_types::U512;
use rocksdb::{DBWithThreadMode, SingleThreaded};
use serde::{Deserialize, Serialize};

use crate::crypto;

use super::PublicKey;

// TODO: Convert to struct with inner u64 or u128?
type AccountChainIndex = u64;
type GroupIndex = u64;
type GroupIdIndex = u64;

#[derive(Debug, Serialize, Deserialize)]
pub struct AccountChain {
    /// The accounts in the `AccountChain`
    accounts: Vec<AccountRow>,

    /// Index from public key to vector index
    #[serde(skip_serializing, skip_deserializing)]
    index_by_pubkey: HashMap<PublicKey, AccountChainIndex>,

    /// Mapping from group to a list of its tenants
    #[serde(skip_serializing, skip_deserializing)]
    index_by_group: HashMap<GroupIndex, Vec<AccountChainIndex>>,

    #[serde(skip_serializing, skip_deserializing)]
    db: Option<Arc<DBWithThreadMode<SingleThreaded>>>,
}

// TODO: Add a signature for hash of previous row for chaining
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AccountRow {
    pub group: GroupIndex,
    pub id_in_group: GroupIdIndex,
    pub public_key: PublicKey,
    pub witness_id: PublicKey,
    pub witness_signature: U512,
    pub foreign_platform_keys: Vec<U512>,
}

impl AccountRow {
    pub fn as_libp2p_peer_id(&self) -> PeerId {
        let public_key = self.verifying_key();
        // FIXME: We shouldn't panic here
        let libp2p_public_key = ed25519::PublicKey::try_from_bytes(public_key.as_bytes())
            .expect("couldn't convert libcore's VerifyingKey to libp2p's PublicKey");
        PeerId::from_public_key(&libp2p::identity::PublicKey::from(libp2p_public_key))
    }

    pub fn verifying_key(&self) -> ed25519_dalek::VerifyingKey {
        let mut witness_public_key = [0; 32];
        self.public_key.to_big_endian(&mut witness_public_key);
        crypto::keypair::VerifyingKey::from_bytes(&witness_public_key).unwrap()
    }

    // TODO: This will change with the introduction of AI into the system
    pub fn is_witness(&self) -> bool {
        self.id_in_group == 0
    }
}

impl AccountChain {
    pub fn new(rows: Vec<AccountRow>) -> AccountChain {
        let mut chain = Self {
            accounts: rows,
            db: None,
            index_by_pubkey: HashMap::new(),
            index_by_group: HashMap::new(),
        };
        chain.index();
        chain
    }

    fn index(&mut self) {
        self.index_by_pubkey = self
            .accounts
            .iter()
            .enumerate()
            .map(|(i, r)| (r.public_key, i as AccountChainIndex))
            .collect();
        let mut index_by_group: HashMap<GroupIndex, Vec<AccountChainIndex>> = HashMap::new();
        self.accounts.iter_mut().enumerate().for_each(|(i, r)| {
            let group = index_by_group.entry(r.group).or_default();
            group.push(i as AccountChainIndex);
            r.id_in_group = (group.len() - 1).try_into().unwrap();
        });
        self.index_by_group = index_by_group;
    }

    fn db_account_prefix() -> String {
        "account".to_string()
    }

    fn db_account_key(public_key: &PublicKey) -> String {
        Self::db_account_prefix() + &public_key.to_string()
    }

    fn db_group_prefix() -> String {
        "accgroup".to_string()
    }

    fn db_group_id_prefix(id: GroupIndex) -> String {
        Self::db_group_prefix() + &id.to_string()
    }

    // TODO: Make into macro
    fn db_group_key(group: GroupIndex, id_in_group: GroupIdIndex) -> String {
        Self::db_group_id_prefix(group) + &id_in_group.to_string()
    }

    pub fn with_storage(mut self, db: Arc<DBWithThreadMode<SingleThreaded>>) -> Self {
        self.db = Some(db);
        self
    }

    fn has_db(&self, public_key: &PublicKey) -> bool {
        let db = self.db.as_ref().unwrap();
        let key = Self::db_account_key(public_key);
        return match db.get_pinned(&key) {
            Ok(data) => data.is_some(),
            Err(e) => panic!("error getting {key} from db: {e}"),
        };
    }

    pub fn has(&self, public_key: &PublicKey) -> bool {
        if self.db.is_some() {
            return self.has_db(public_key);
        }
        self.index_by_pubkey.contains_key(public_key)
    }

    // TODO: add group's data too?
    fn add_db(&mut self, account: AccountRow) -> anyhow::Result<()> {
        let db = self.db.as_ref().unwrap();
        // TODO: batch_write?
        db.put(
            Self::db_account_key(&account.public_key),
            serialize(&account)?,
        )?;
        db.put(
            Self::db_group_key(account.group, account.id_in_group),
            serialize(&account)?,
        )?;

        Ok(())
    }

    pub fn add(&mut self, account: AccountRow) -> anyhow::Result<()> {
        if self.index_by_pubkey.contains_key(&account.public_key) {
            bail!("account table already contains key");
        }
        let len = self.accounts.len();
        self.index_by_pubkey
            .insert(account.public_key, len as AccountChainIndex);
        self.accounts.push(account.clone());
        let group_id = len - 1;
        let group = self.index_by_group.entry(account.group).or_default();
        // TODO: pushing group_id to group doesn't make a lot of sense,
        // will it be like { 1 -> [0,1,2,3], 2 -> [4,5,6,7] }
        // or { 1 -> [0,1,2,3], 2 -> [0,1,2,3] } ?
        // and why is it useful
        group.push(group_id as GroupIndex);
        if self.db.is_some() {
            return self.add_db(account);
        }
        Ok(())
    }

    fn get_account_db(&self, identity: &PublicKey) -> Result<Option<AccountRow>> {
        let db = self.db.as_ref().unwrap();
        let data: Option<AccountRow> = db
            .get_pinned(Self::db_account_key(identity))?
            .map(|data| deserialize(&data).expect("unexpected data in db"));
        Ok(data)
    }

    pub fn get_group_members(&self, identity: &PublicKey) -> Option<&Vec<AccountChainIndex>> {
        // if let Some(db) = self.db.as_ref() {
        //     let Some(account) = (match self.get_account_db(identity) {
        //         Ok(maybe_account) => maybe_account,
        //         Err(e) => return None,
        //     }) else {
        //         return None;
        //     };
        //
        //     let iter = db.prefix_iterator(Self::db_group_id_prefix(account.group));
        //     let rows: Vec<_> = iter
        //         .into_iter()
        //         .map(|row| {
        //             if let Err(e) = row {
        //                 panic!("error iterating over db_group_id prefix: {e}");
        //             } else {
        //                 let (k, v) = row.unwrap();
        //                 let account_row: AccountRow =
        //                     bincode::deserialize(&v).expect("expected db data to deserialize");
        //                 account_row
        //             }
        //         })
        //         .collect();
        //     return Some(rows);
        // }
        if let Some(account_idx) = self.index_by_pubkey.get(identity) {
            // FIXME: this seems wrong
            return self.index_by_group.get(account_idx);
        }
        None
    }

    pub fn get_groups(&self) -> hash_map::Keys<GroupIndex, Vec<AccountChainIndex>> {
        self.index_by_group.keys()
    }

    pub fn get_next_group_and_id(&mut self) -> (GroupIndex, GroupIdIndex) {
        let next_group_index: u64;
        if let Some(last_group) = self.index_by_group.keys().max() {
            let last_group = *last_group;
            // TODO: Add actual check for whether the group is full
            let last_group_is_full = false;
            next_group_index = if last_group_is_full {
                last_group + 1
            } else {
                last_group
            };
        } else {
            next_group_index = 0;
        }
        let group = self.index_by_group.entry(next_group_index).or_default();
        let last_id_in_group = group.iter().max();
        let next_id_in_next_group: GroupIdIndex = if let Some(id) = last_id_in_group {
            id + 1
        } else {
            0
        };
        (next_group_index, next_id_in_next_group)
    }

    pub fn get_account_row(&self, identity: &PublicKey) -> Option<AccountRow> {
        if let Some(db) = self.db.as_ref() {
            match db.get_pinned(Self::db_account_key(identity)) {
                Ok(data) => {
                    return data.map(|row| bincode::deserialize(&row).expect("deserialize expected"));
                },
                Err(e) => {
                    tracing::error!("db error: {e}");
                    panic!("db error: {e}")
                },
            }
        }
        let idx = self.index_by_pubkey.get(identity);
        if let Some(idx) = idx {
            return Some(self.accounts[*idx as usize].clone());
        }
        None
    }

    pub fn get_account_row_by_group_and_group_id(
        &self,
        group: GroupIndex,
        group_id: GroupIdIndex,
    ) -> Option<AccountRow> {
        if let Some(db) = self.db.as_ref() {
            let data = db.get_pinned(Self::db_group_key(group, group_id)).ok()?;
            return data.map(|row| bincode::deserialize(&row).expect("expected to deserialize"))
        }
        let group = self.index_by_group.get(&group)?;
        let idx: usize = group[<usize>::try_from(group_id).unwrap()]
            .try_into()
            .expect("Failed to convert account_idx to usize");
        Some(self.accounts[idx].clone())
    }

    // TODO: rm
    pub fn get_witness_row(&self, group: GroupIndex) -> Option<&AccountRow> {
        let group = self.index_by_group.get(&group)?;
        let idx: usize = group[<usize>::try_from(0).unwrap()]
            .try_into()
            .expect("Failed to convert account_idx to usize");
        Some(&self.accounts[idx])
    }

    pub fn accounts(&self) -> &Vec<AccountRow> {
        &self.accounts
    }
    pub fn accounts_mut(&mut self) -> &mut Vec<AccountRow> {
        &mut self.accounts
    }
}
