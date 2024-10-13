use crate::crypto;
use primitive_types::U512;

#[derive(Debug)]
pub struct AccountTable {
    pub accounts: Vec<AccountRow>,
}

#[derive(Debug)]
pub struct AccountRow {
    pub group: u128,
    pub id_in_group: u128,
    pub public_key: crypto::keypair::VerifyingKey,
    pub foreign_platform_keys: Vec<U512>
}
