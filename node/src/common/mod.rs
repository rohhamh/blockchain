pub mod indexed_vector;

use anyhow::{bail, Result};
use libcore::common::get_next_witnesses;
use libcore::encode::serialize;
use libcore::primitives::{
    AccountChain, AccountRow, Blockchain, PublicKey, PublishMessage, PublishMessageKind, TrxChain,
};
use primitive_types::U256;
use std::io::{Read, Write};
use std::{fs, path::Path};
use tokio::sync::OwnedMutexGuard;

use libcore::crypto::keypair::{self, Keypair};

use crate::network::p2p::Swarm;

pub fn get_keypair(data_dir: &str) -> Result<Keypair> {
    let key_path = Path::new(&data_dir).join("account.key");
    if !Path::exists(&key_path) {
        if let Some(parent) = key_path.parent() {
            if !Path::exists(parent) {
                fs::create_dir_all(parent)?;
                tracing::info!("created directory {}", parent.to_string_lossy());
            }
        }
        let keypair = keypair::generate_keypair();
        let mut key_file = fs::File::create_new(key_path)?;
        tracing::info!(
            "new key generated {}",
            serde_json::to_value(U256::from(keypair.signing_key.verifying_key().to_bytes()))?
        );
        key_file.write_all(keypair.signing_key.as_bytes())?;
        return Ok(keypair);
    }
    let mut key_file = fs::File::open(key_path.clone())?;
    assert_eq!(key_file.metadata()?.len(), 32);
    let mut key_bytes: [u8; 32] = [0; 32];
    let _ = key_file.read_exact(&mut key_bytes);
    let keypair = Keypair::from_bytes(key_bytes);
    let pubkey: U256 = keypair.u256_pubkey();
    tracing::info!(
        "recovered key from {}, key: {}",
        data_dir,
        serde_json::to_value(pubkey).unwrap()
    );
    Ok(keypair)
}

pub fn add_self_account_row(
    swarm: &mut Swarm,
    net: &str,
    mut blockchain: OwnedMutexGuard<Blockchain>,
    account_row: AccountRow,
) -> anyhow::Result<()> {
    tracing::debug!("adding self account row {:?}", account_row);
    let msg = PublishMessage {
        sender_pubkey: account_row.public_key,
        message: PublishMessageKind::AccountRow(account_row.clone()),
    };
    let serialized_msg = &serialize(&msg)?;
    let _msg_id = swarm.publish(net, serialized_msg)?;
    blockchain
        .get_account_chain_mut()
        .add(account_row.clone())?;
    Ok(())
}

// TODO: add group support
pub fn get_account_chain_next_witnesses(
    chain: &AccountChain,
    identity: PublicKey,
) -> Result<Vec<AccountRow>> {
    let accounts = chain.accounts();
    let Some(last_account) = accounts.last() else {
        bail!("empty account chain");
    };

    // TODO: support more, define a way to choose this number
    let witness_count_to_choose = 1;

    let pubkey_array = last_account.public_key.0;
    let seed = pubkey_array
        .into_iter()
        .fold(0u64, |acc, subarray| acc ^ subarray);

    let mut range = (0..=last_account.id_in_group).collect::<Vec<_>>();
    if let Some(row) = chain.get_account_row(&identity)? {
        // TODO: do not unwrap?
        range.remove(row.id_in_group.try_into().unwrap());
    }
    if range.is_empty() {
        tracing::debug!("not enough peers in account_chain: {chain:?}");
        bail!("not enough peers to choose from")
    }

    get_next_witnesses(chain, seed, witness_count_to_choose, range)
}

pub fn get_trx_chain_next_witnesses<'a>(
    account_chain: &'a AccountChain,
    trx_chain: &'a TrxChain,
    identity: PublicKey,
) -> Result<Vec<AccountRow>> {
    let accounts = account_chain.accounts();
    let Some(last_account) = accounts.last() else {
        bail!("empty account chain");
    };
    let Some(last_trx) = trx_chain.get_last() else {
        bail!("empty trx chain");
    };

    let mut range = (0..=last_account.id_in_group).collect::<Vec<_>>();
    if let Some(row) = account_chain.get_account_row(&identity)? {
        // TODO: do not unwrap?
        range.remove(row.id_in_group.try_into().unwrap());
    }

    if range.is_empty() {
        tracing::debug!("not enough peers in account_chain: {account_chain:?}");
        bail!("not enough peers to choose from")
    }

    let seed = last_trx.hash.clone().unwrap().low_u64();

    get_next_witnesses(account_chain, seed, 1, range)
}
