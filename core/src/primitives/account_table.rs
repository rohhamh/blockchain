use std::{collections::HashMap, error::Error};

use primitive_types::U512;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AccountTable {
    /// The accounts in the `AccountTable`
    accounts: Vec<AccountRow>,

    /// Index from public key to vector index
    #[serde(skip_serializing)]
    index_by_pubkey: HashMap<U512, U512>,

    /// Mapping from group to a list of its tenants
    #[serde(skip_serializing)]
    index_by_group: HashMap<u128, Vec<U512>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AccountRow {
    pub group: u128,
    pub id_in_group: u128,
    pub public_key: U512,
    pub foreign_platform_keys: Vec<U512>,
}

impl AccountTable {
    pub fn new(rows: Vec<AccountRow>) -> AccountTable {
        let index_by_pubkey = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.public_key, i.into()))
            .collect();
        let mut index_by_group: HashMap<u128, Vec<U512>> = HashMap::new();
        rows.iter().enumerate().for_each(|(i, r)| {
            let group = index_by_group
                .entry(r.group)
                .or_default();
            group.push(i.into());
        });
        Self {
            accounts: rows,
            index_by_pubkey,
            index_by_group,
        }
    }
    pub fn has(&self, public_key: &U512) -> bool {
        self.index_by_pubkey.contains_key(public_key)
    }

    pub fn add(&mut self, account: AccountRow) -> Result<(), Box<dyn Error>> {
        if self.index_by_pubkey.contains_key(&account.public_key) {
            return Err("account table already contains key")?;
        }
        let len = self.accounts.len();
        self.index_by_pubkey.insert(account.public_key, len.into());
        self.accounts.push(account);
        Ok(())
    }

    pub fn accounts(&self) -> &Vec<AccountRow> {
        &self.accounts
    }
}
