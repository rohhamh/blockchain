use crate::{primitives::Timestamp, rocksdb_make_key};
use std::{
    collections::{HashMap, HashSet},
    fmt::Display,
    sync::Arc,
};

use anyhow::{bail, Result};
use bincode::{deserialize, serialize};
use ed25519_dalek::{ed25519::signature::SignerMut, Signature, SigningKey};
use libp2p::{identity::ed25519, PeerId};
use primitive_types::U512;
use serde::{Deserialize, Serialize};

use crate::{
    common::{RocksDB, RocksDBPrefixes},
    crypto,
};

use super::PublicKey;

// TODO: Convert to struct with inner u64 or u128?
type AccountChainIndex = u64;
type GroupIndex = u64;
type GroupIdIndex = u64;

// FIXME: AccountChain shouldn't be clone
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountChain {
    /// The accounts in the `AccountChain`
    accounts: Vec<AccountRow>,

    /// Index from public key to vector index
    /// TODO: use `Cell` to avoid taking mutable references to self for updating index
    #[serde(skip_serializing)]
    index_by_pubkey: HashMap<PublicKey, AccountChainIndex>,

    /// Mapping from group to a list of its members
    #[serde(skip_serializing)]
    index_by_group: HashMap<GroupIndex, Vec<AccountChainIndex>>,

    #[serde(skip_serializing, skip_deserializing)]
    db: Option<Arc<RocksDB>>,
}

// TODO: Add a signature for hash of previous row for chaining
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub group: GroupIndex,
    pub id_in_group: GroupIdIndex,
    pub public_key: PublicKey,
    pub witness_id: PublicKey,
    pub witness_signature: U512,
    pub foreign_platform_keys: Vec<U512>,
    // TODO: this isn't tested
    pub timestamp: Timestamp,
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
        let mut public_key = [0; 32];
        self.public_key.to_big_endian(&mut public_key);
        crypto::keypair::VerifyingKey::from_bytes(&public_key).unwrap()
    }

    pub fn witness_verifying_key(&self) -> ed25519_dalek::VerifyingKey {
        let mut witness_public_key = [0; 32];
        self.witness_id.to_big_endian(&mut witness_public_key);
        crypto::keypair::VerifyingKey::from_bytes(&witness_public_key).unwrap()
    }

    // TODO: This will change with the introduction of AI into the system
    pub fn is_witness(&self) -> bool {
        self.id_in_group == 0
    }

    pub fn tbs(&self) -> Vec<u8> {
        tracing::trace!("generating tbs for {self:?}");
        let mut public_key = [0; 32];
        self.public_key.to_big_endian(&mut public_key);
        let tbs = [
            &self.group.to_be_bytes()[..],
            &self.id_in_group.to_be_bytes()[..],
            &public_key,
        ]
        .concat();
        tracing::trace!("tbs of account row: {tbs:?}");
        tbs
    }

    pub fn sign_as_witness(&mut self, mut key: SigningKey) {
        tracing::debug!("signing self as witness: {self:?}");
        self.witness_signature = key.sign(&self.tbs()).to_bytes().into();
        self.witness_id = key.verifying_key().to_bytes().into()
    }

    pub fn verify_witness_signature(&self) -> Result<()> {
        tracing::trace!("verifying witness signature: {self:?}");

        let mut signature_bytes = [0; 64];
        self.witness_signature.to_big_endian(&mut signature_bytes);
        let signature = Signature::from_bytes(&signature_bytes);
        Ok(self
            .witness_verifying_key()
            .verify_strict(&self.tbs(), &signature)?)
    }
}

impl Display for AccountRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&serde_json::to_string(self).unwrap())
    }
}

impl AccountChain {
    pub fn new(rows: Vec<AccountRow>) -> AccountChain {
        let mut chain = Self {
            accounts: rows.clone(),
            db: None,
            index_by_pubkey: HashMap::new(),
            index_by_group: HashMap::new(),
        };
        chain.index();
        chain
    }

    /// Instantiates a new `AccountRow` with the next group and id that can be added to the chain
    /// Returns Ok(None) if identity already exists
    pub fn new_row(&mut self, identity: PublicKey) -> Result<Option<AccountRow>> {
        if self.has(&identity)? {
            return Ok(None);
        }
        let (g, gid) = self.get_next_group_and_id();

        Ok(Some(AccountRow {
            group: g,
            id_in_group: gid,
            public_key: identity,
            witness_id: 0.into(),
            witness_signature: 0.into(),
            foreign_platform_keys: vec![],
            timestamp: Timestamp::now(),
        }))
    }

    fn index(&mut self) {
        self.index_by_pubkey = self
            .accounts
            .iter()
            .enumerate()
            .map(|(i, r)| (r.public_key, i as AccountChainIndex))
            .collect();
        let mut index_by_group: HashMap<GroupIndex, Vec<AccountChainIndex>> = HashMap::new();
        self.accounts.iter().enumerate().for_each(|(i, r)| {
            let group = index_by_group.entry(r.group).or_default();
            group.push(i as AccountChainIndex);
        });
        self.index_by_group = index_by_group;
    }

    fn db_account_key(public_key: &PublicKey) -> Vec<u8> {
        let mut key = [0u8; 32];
        public_key.to_big_endian(&mut key);
        rocksdb_make_key!(RocksDBPrefixes::Account, &key)
    }

    fn db_group_key(group: GroupIndex, id_in_group: GroupIdIndex) -> Vec<u8> {
        rocksdb_make_key!(
            RocksDBPrefixes::AccountGroup,
            &group.to_be_bytes(),
            &id_in_group.to_be_bytes(),
        )
    }

    fn db_group_prefix() -> Vec<u8> {
        rocksdb_make_key!(RocksDBPrefixes::AccountGroup)
    }

    fn db_group_prefix_g(group: GroupIndex) -> Vec<u8> {
        rocksdb_make_key!(RocksDBPrefixes::AccountGroup, &group.to_be_bytes())
    }

    fn db_account_prefix() -> Vec<u8> {
        rocksdb_make_key!(RocksDBPrefixes::Account)
    }

    pub fn with_storage(mut self, db: Arc<RocksDB>) -> Self {
        self.db = Some(db);
        self
    }

    fn has_db(&self, public_key: &PublicKey) -> Result<bool> {
        let db = self.db.as_ref().unwrap();
        let key = Self::db_account_key(public_key);
        match db.get_pinned(&key) {
            Ok(Some(_)) => Ok(true),
            Ok(None) => Ok(false),
            Err(e) => bail!(e),
        }
    }

    pub fn has(&self, public_key: &PublicKey) -> Result<bool> {
        if self.db.is_some() {
            return self.has_db(public_key);
        }
        Ok(self.index_by_pubkey.contains_key(public_key))
    }

    fn add_db(&mut self, account: AccountRow) -> anyhow::Result<()> {
        let db = self.db.as_ref().unwrap();
        let acc = serialize(&account)?;
        // TODO: batch_write?
        db.put(Self::db_account_key(&account.public_key), &acc)?;
        db.put(Self::db_group_key(account.group, account.id_in_group), &acc)?;

        Ok(())
    }

    pub fn add(&mut self, account: AccountRow) -> anyhow::Result<()> {
        if self.has(&account.public_key)? {
            bail!("account table already contains key");
        }
        if self.db.is_some() {
            return self.add_db(account);
        }
        self.accounts.push(account.clone());
        let idx = self.accounts.len() - 1;
        self.index_by_pubkey
            .insert(account.public_key, idx as AccountChainIndex);
        let group_id = idx;
        let group = self.index_by_group.entry(account.group).or_default();
        group.push(group_id as GroupIndex);
        Ok(())
    }

    fn get_account_row_db(&self, identity: &PublicKey) -> Result<Option<AccountRow>> {
        let db = self.db.as_ref().unwrap();
        let data: Option<AccountRow> = db
            .get_pinned(Self::db_account_key(identity))?
            .map(|data| deserialize(&data).expect("unexpected data in db"));
        Ok(data)
    }

    pub fn get_fellow_group_members(&self, identity: &PublicKey) -> Option<Vec<AccountRow>> {
        if let Some(db) = self.db.as_ref() {
            let account = self.get_account_row_db(identity).ok()??;
            let prefix = Self::db_group_prefix_g(account.group);
            let iter = db.prefix_iterator(&prefix);
            let rows: Vec<_> = iter
                .into_iter()
                .take_while(|r| {
                    let (k, _) = r.clone().expect("error iterating over db_group_id prefix");
                    k.starts_with(&prefix)
                })
                .map(|row| {
                    let (_, v) = row.expect("error iterating over db_group_id prefix");
                    let account_row: AccountRow =
                        bincode::deserialize(&v).expect("expected db data to deserialize");
                    account_row
                })
                .collect();
            return Some(rows);
        }
        let account_idx = self.index_by_pubkey.get(identity)?;
        let account = &self.accounts[*account_idx as usize];
        let group_indices = self.index_by_group.get(&account.group)?;
        let accounts = group_indices
            .iter()
            .map(|i| self.accounts[*i as usize].clone())
            .collect();
        Some(accounts)
    }

    pub fn get_groups(&self) -> Vec<GroupIndex> {
        if let Some(db) = self.db.as_ref() {
            let prefix = Self::db_group_prefix();
            let iter = db.prefix_iterator(&prefix);
            let mut groups = HashSet::new();
            for result in iter {
                let (key, _) = result.expect("failed to iterate over groups");
                let key_parts: Vec<_> = key.split(|byte| *byte == 0xFF).collect();
                if key_parts[0] != prefix {
                    break;
                }
                let mut bytes: [u8; 8] = [0u8; 8];
                for (i, _) in bytes.into_iter().enumerate() {
                    bytes[i] = key_parts[1][i];
                }
                let group: GroupIndex = u64::from_be_bytes(bytes);
                groups.insert(group);
            }
            return groups.into_iter().collect();
        }
        self.index_by_group.keys().cloned().collect()
    }

    pub fn get_next_group_and_id(&mut self) -> (GroupIndex, GroupIdIndex) {
        let last_group_is_full = false;
        if let Some(db) = self.db.as_ref() {
            // This is inefficient. A better approach would be to store metadata in a separate key.
            let groups = self.get_groups();
            let mut next_group_index = *groups.iter().max().unwrap_or(&0);
            if last_group_is_full {
                next_group_index += 1;
            }
            let prefix = Self::db_group_prefix_g(next_group_index);
            let iter = db.prefix_iterator(&prefix);
            let last_id_in_group = iter
                .take_while(|r| {
                    let (k, _) = r.clone().expect("failted to iterate over groups");
                    k.starts_with(&prefix)
                })
                .count();
            return (next_group_index, last_id_in_group as GroupIdIndex);
        }

        let next_group_index: u64;
        tracing::trace!("keys: {:?}", self.index_by_group.keys());
        if let Some(last_group) = self.index_by_group.keys().max() {
            let last_group = *last_group;
            // TODO: Add actual check for whether the group is full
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
        tracing::debug!(
            "next_group_index: {}, next_id_in_next_group: {} among {:?}",
            next_group_index,
            next_id_in_next_group,
            group,
        );
        // dbg!(format!(
        //     "next_group_index: {}, next_id_in_next_group: {} among {:?}",
        //     next_group_index, next_id_in_next_group, group,
        // ));
        (next_group_index, next_id_in_next_group)
    }

    pub fn get_account_row(&self, identity: &PublicKey) -> Result<Option<AccountRow>> {
        if self.db.is_some() {
            return self.get_account_row_db(identity);
        }
        let idx = self.index_by_pubkey.get(identity);
        if let Some(idx) = idx {
            return Ok(Some(self.accounts[*idx as usize].clone()));
        }
        Ok(None)
    }

    pub fn get_account_row_by_group_and_group_id(
        &self,
        group: GroupIndex,
        group_id: GroupIdIndex,
    ) -> Option<AccountRow> {
        if let Some(db) = self.db.as_ref() {
            tracing::trace!("reading account row from db");
            let data = db.get_pinned(Self::db_group_key(group, group_id)).ok()?;
            return data.map(|row| bincode::deserialize(&row).expect("expected to deserialize"));
        }
        let group = self.index_by_group.get(&group)?;
        let idx: usize = group[<usize>::try_from(group_id).unwrap()]
            .try_into()
            .expect("Failed to convert account_idx to usize");
        Some(self.accounts[idx].clone())
    }

    pub fn get_witness_row(&self, group: GroupIndex) -> Option<AccountRow> {
        self.get_account_row_by_group_and_group_id(group, 0)
    }

    pub fn accounts(&self) -> Vec<AccountRow> {
        let mut accounts: Vec<AccountRow>;
        if let Some(db) = self.db.as_ref() {
            let prefix = Self::db_account_prefix();
            let iter = db.prefix_iterator(&prefix);
            accounts = iter
                .into_iter()
                .take_while(|r| {
                    let (k, _) = r.clone().expect("error iterating over db_group_id prefix");
                    k.starts_with(&prefix)
                })
                .map(|row| {
                    let (_, v) = row.expect("error iterating over db_group_id prefix");
                    let account_row: AccountRow =
                        bincode::deserialize(&v).expect("expected db data to deserialize");
                    account_row
                })
                .collect();
        } else {
            accounts = self.accounts.clone();
        }
        accounts.sort_by_key(|a| a.timestamp.clone());
        accounts
    }

    pub fn accounts_mut(&mut self) -> &mut Vec<AccountRow> {
        &mut self.accounts
    }

    pub fn add_from_chain(&mut self, chain: AccountChain) -> Result<()> {
        for account in chain.accounts {
            if let Err(err) = self.add(account) {
                tracing::warn!("error adding account from another chain: {err}")
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use primitive_types::U256;
    use primitive_types::U512;
    use rocksdb::DBWithThreadMode;
    use rocksdb::ErrorKind;
    use rocksdb::MultiThreaded;
    use rocksdb::Options;
    use rocksdb::DB;

    use crate::primitives::Timestamp;

    use super::AccountChain;
    use super::AccountRow;

    fn u256_1() -> U256 {
        U256([1, 1, 1, 1])
    }

    fn u256_2() -> U256 {
        U256([2, 2, 2, 2])
    }

    fn u256_3() -> U256 {
        U256([3, 3, 3, 3])
    }

    fn new_chain_no_db(rows: Vec<AccountRow>) -> AccountChain {
        AccountChain::new(rows)
    }

    fn db() -> DBWithThreadMode<MultiThreaded> {
        let db_path = format!(
            "/tmp/blockchain/rocksdb/{}-{}",
            chrono::Local::now().to_rfc3339(),
            &rand::random::<u32>()
        );
        dbg!(&db_path);
        if let Err(e) = DB::destroy(&Options::default(), &db_path) {
            if e.kind() != ErrorKind::IOError
                || !e.to_string().ends_with("No such file or directory")
            {
                panic!("failed to clean the rocksdb data directory before creating a new one: {e}");
            }
        }
        DBWithThreadMode::open_default(&db_path).expect("failed to init db")
    }

    fn new_chain(rows: Vec<AccountRow>) -> AccountChain {
        let mut chain = AccountChain::new(vec![]).with_storage(Arc::new(db()));
        for row in rows {
            chain.add(row).unwrap();
        }
        chain
    }

    fn two_rows() -> Vec<AccountRow> {
        vec![
            AccountRow {
                group: 0,
                id_in_group: 0,
                public_key: u256_1(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: Default::default(),
            },
            AccountRow {
                group: 0,
                id_in_group: 1,
                public_key: u256_2(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: Default::default(),
            },
        ]
    }

    #[test]
    fn new() {
        let chain = new_chain_no_db(two_rows());
        assert_eq!(chain.accounts.len(), 2);
        assert_eq!(chain.index_by_pubkey.len(), 2);
        assert_eq!(chain.index_by_group.len(), 1);
    }

    #[test]
    fn has() {
        let chain = new_chain(two_rows());
        assert!(chain.has(&u256_1()).unwrap());
        assert!(!chain.has(&u256_3()).unwrap());
    }

    #[test]
    fn has_no_db() {
        let chain = new_chain_no_db(two_rows());
        assert!(chain.has(&u256_1()).unwrap());
        assert!(!chain.has(&u256_3()).unwrap());
    }

    #[test]
    fn get_account_row_by_group_and_group_id_no_db() {
        let chain = new_chain_no_db(two_rows());
        let row = chain.get_account_row_by_group_and_group_id(0, 0);
        assert!(row.is_some());
        assert_eq!(row.unwrap().public_key, u256_1());
    }

    #[test]
    fn add_no_db() {
        let mut chain = new_chain_no_db(vec![]);
        let row = two_rows()[0].clone();
        chain.add(row.clone()).unwrap();
        let Ok(Some(returned_row)) = chain.get_account_row(&u256_1()) else {
            panic!("couldn't get row")
        };
        assert_eq!(returned_row, row);

        assert!(chain
            .index_by_pubkey
            .get(&row.public_key)
            .is_some_and(|r| *r == 0));
        assert!(chain
            .index_by_group
            .get(&row.group)
            .is_some_and(|r| *r == vec![0]));

        let row2 = two_rows()[1].clone();
        chain.add(row2.clone()).unwrap();
        let Ok(Some(returned_row2)) = chain.get_account_row(&u256_2()) else {
            panic!("couldn't get row2")
        };
        assert_eq!(returned_row2, row2);

        let Some(row2_idx_by_pubkey) = chain.index_by_pubkey.get(&row2.public_key) else {
            panic!("couldn't retreive row by public key")
        };
        assert!(*row2_idx_by_pubkey == 1);

        let Some(row2_group_by_pubkey) = chain.index_by_group.get(&row2.group) else {
            panic!("couldn't retreive row by public key")
        };
        assert!(*row2_group_by_pubkey == vec![0, 1]);
    }

    #[test]
    fn add() {
        let mut chain = new_chain(vec![]);
        chain.add(two_rows()[0].clone()).unwrap();
        let row = chain.get_account_row(&u256_1());
        assert!(row.is_ok_and(|r| r.is_some()));
    }

    #[test]
    fn get_account_row_by_group_and_group_id() {
        let chain = new_chain(two_rows());
        let row = chain.get_account_row_by_group_and_group_id(0, 0);
        assert!(row.is_some());
        assert_eq!(row.unwrap().public_key, u256_1());
    }

    #[test]
    fn get_fellow_group_members() {
        let chain = new_chain(two_rows());
        let members = chain.get_fellow_group_members(&u256_1());
        assert!(members.is_some());
        assert_eq!(members.unwrap().len(), 2);
    }

    #[test]
    fn get_fellow_group_members_no_db() {
        let chain = new_chain_no_db(two_rows());
        let members = chain.get_fellow_group_members(&u256_1());
        assert!(members.is_some());
        assert_eq!(members.unwrap().len(), 2);
    }

    #[test]
    fn get_groups() {
        let mut chain = new_chain(two_rows());
        chain
            .add(AccountRow {
                group: 1,
                id_in_group: 0,
                public_key: u256_3(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: Default::default(),
            })
            .unwrap();
        let groups = chain.get_groups();
        assert_eq!(groups.len(), 2);
        assert!(groups.contains(&0));
        assert!(groups.contains(&1));
    }

    #[test]
    fn get_groups_no_db() {
        let mut chain = new_chain_no_db(two_rows());
        chain
            .add(AccountRow {
                group: 1,
                id_in_group: 0,
                public_key: u256_3(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: Default::default(),
            })
            .unwrap();
        let groups = chain.get_groups();
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn get_next_group_and_id() {
        let mut chain = new_chain(two_rows());
        let (group, id) = chain.get_next_group_and_id();
        assert_eq!(group, 0);
        assert_eq!(id, 2);
    }

    #[test]
    fn get_next_group_and_id_no_db() {
        let mut chain = new_chain_no_db(two_rows());
        let (group, id) = chain.get_next_group_and_id();
        assert_eq!(group, 0);
        assert_eq!(id, 2);
    }

    #[test]
    fn get_witness_row() {
        let chain = new_chain(two_rows());
        let witness = chain.get_witness_row(0);
        assert!(witness.is_some());
        assert_eq!(witness.unwrap().id_in_group, 0);
    }

    #[test]
    fn get_witness_row_no_db() {
        let chain = new_chain_no_db(two_rows());
        let witness = chain.get_witness_row(0);
        assert!(witness.is_some());
        assert_eq!(witness.unwrap().id_in_group, 0);
    }

    #[test]
    fn add_duplicate() {
        let mut chain = new_chain(two_rows());
        let res = chain.add(two_rows()[0].clone());
        assert!(res.is_err());
    }

    #[test]
    fn add_duplicate_no_db() {
        let mut chain = new_chain_no_db(two_rows());
        let res = chain.add(two_rows()[0].clone());
        assert!(res.is_err());
    }

    #[test]
    fn accounts_no_db() {
        let chain = new_chain_no_db(two_rows());
        let accounts = chain.accounts();
        assert_eq!(accounts.len(), 2);
    }

    #[test]
    fn accounts_unordered_no_db() {
        let t = Timestamp::default();
        let rows = vec![
            AccountRow {
                group: 0,
                id_in_group: 1,
                public_key: u256_2(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: t.clone(),
            },
            AccountRow {
                group: 0,
                id_in_group: 0,
                public_key: u256_1(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: Timestamp(t.0 - 100),
            },
        ];
        let chain = new_chain_no_db(rows.clone());
        let accounts = chain.accounts();
        assert_eq!(accounts.last().unwrap().clone(), rows[0]);
    }

    #[test]
    fn accounts() {
        let chain = new_chain(two_rows());
        let accounts = chain.accounts();
        assert_eq!(accounts.len(), 2);
    }

    #[test]
    fn accounts_unordered() {
        let t = Timestamp::default();
        // rocksdb will order them by public_key, so the bigger one is put first. This makes it
        // possible to test whether the account with the highest timestamp will be the last
        // regardless of the order in rocksdb.
        let rows = vec![
            AccountRow {
                group: 0,
                id_in_group: 1,
                public_key: u256_2(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: t.clone(),
            },
            AccountRow {
                group: 0,
                id_in_group: 0,
                public_key: u256_1(),
                witness_id: u256_2(),
                witness_signature: U512::from(u256_2()),
                foreign_platform_keys: vec![],
                timestamp: Timestamp(t.0 - 100),
            },
        ];
        let chain = new_chain(rows.clone());
        let accounts = chain.accounts();
        assert_eq!(accounts.last().unwrap().clone(), rows[0]);
    }

    #[test]
    fn add_from_chain() {
        let mut chain1 = new_chain_no_db(vec![]);
        let chain2 = new_chain_no_db(two_rows());
        chain1.add_from_chain(chain2).unwrap();
        assert_eq!(chain1.accounts.len(), 2);
        assert!(chain1.has(&u256_1()).unwrap());
        assert!(chain1.has(&u256_2()).unwrap());
    }

    #[test]
    fn sign_and_verify_witness_signature() {
        let mut row = two_rows()[0].clone();
        let witness_keypair = crate::crypto::keypair::generate_keypair();
        row.sign_as_witness(witness_keypair.signing_key);
        assert!(row.verify_witness_signature().is_ok());
    }

    #[test]
    fn new_row() {
        let mut chain = new_chain_no_db(two_rows());
        let row = chain.new_row(u256_3());
        assert!(row.is_ok());
        let row = row.unwrap();
        assert!(row.is_some());
        let row = row.unwrap();
        assert_eq!(row.public_key, u256_3());
        assert_eq!(row.group, 0);
        assert_eq!(row.id_in_group, 2);
    }

    #[test]
    fn new_row_existing() {
        let mut chain = new_chain_no_db(two_rows());
        let row = chain.new_row(u256_1());
        assert!(row.is_ok());
        let row = row.unwrap();
        assert!(row.is_none());
    }
}
