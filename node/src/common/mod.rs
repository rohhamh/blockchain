pub mod tx_pool;

use anyhow::{bail, Result};
use libcore::encode::serialize;
use libcore::primitives::{
    AccountChain, AccountRow, Blockchain, PublishMessage, PublishMessageKind, TrxChain,
};
use primitive_types::U256;
use rand::prelude::IteratorRandom;
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::{fs, path::Path};
use tokio::sync::OwnedMutexGuard;

use libcore::crypto::keypair::{self, Keypair};

use crate::network::p2p::Swarm;

pub fn get_keypair(data_dir: String) -> Result<Keypair> {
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
    let pubkey: U256 = key_bytes.into();
    tracing::info!(
        "recovered key from {}, key: {}",
        data_dir,
        serde_json::to_value(pubkey).unwrap()
    );
    Ok(Keypair::from_bytes(key_bytes))
}

pub fn add_self_account_row(
    swarm: &mut Swarm,
    net: &str,
    mut blockchain: OwnedMutexGuard<Blockchain>,
    account_row: AccountRow,
) -> anyhow::Result<()> {
    blockchain
        .get_account_chain_mut()
        .add(account_row.clone())?;
    tracing::debug!("adding self account row {:?}", account_row);
    let msg = PublishMessage {
        sender_pubkey: account_row.public_key,
        message: PublishMessageKind::AccountRow(account_row),
    };
    let serialized_msg = &serialize(&msg)?;
    let result = swarm.publish(net, serialized_msg);
    if let Err(e) = result {
        return match e {
            libp2p::gossipsub::PublishError::InsufficientPeers => Ok(()),
            _ => Err(e.into()),
        };
    }
    Ok(())
}

// TODO: add group support
pub fn get_account_chain_next_witnesses(chain: &AccountChain) -> Result<Vec<&AccountRow>> {
    let Some(last_account) = chain.accounts().last() else {
        bail!("empty account chain");
    };

    // TODO: support more, define a way to choose this number
    let witness_count_to_choose = 1;

    let pubkey_array = last_account.public_key.0;
    let seed = pubkey_array
        .into_iter()
        .fold(0u64, |acc, subarray| acc ^ subarray);
    let range = (0..=last_account.id_in_group).collect::<Vec<_>>();

    get_next_witnesses(chain, seed, witness_count_to_choose, range)
}

pub fn get_trx_chain_next_witnesses<'a>(
    account_chain: &'a AccountChain,
    trx_chain: &'a TrxChain,
) -> Result<Vec<&'a AccountRow>> {
    let Some(last_account) = account_chain.accounts().last() else {
        bail!("empty account chain");
    };
    let Some(last_trx) = trx_chain.get_last() else {
        bail!("empty trx chain");
    };
    let range = (0..=last_account.id_in_group).collect::<Vec<_>>();
    let seed = last_trx.hash.clone().unwrap().low_u64();

    get_next_witnesses(account_chain, seed, 1, range)
}

fn get_next_witnesses(
    chain: &AccountChain,
    seed: u64,
    witnesses: u32,
    mut range: Vec<u64>,
) -> Result<Vec<&AccountRow>> {
    let mut r = StdRng::seed_from_u64(seed);

    let account_rows: Vec<&AccountRow> = (0..=witnesses)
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

    Ok(account_rows)
}
