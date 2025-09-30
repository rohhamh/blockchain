pub mod indexed_vector;

use anyhow::{bail, Result};
use libcore::common::get_next_witnesses;
use libcore::primitives::{
    AccountChain, AccountRow, Blockchain, Ledger, PeerToPeerMessage, PeerToPeerMessageKind,
    PublicKey, TrxChain,
};
use primitive_types::U256;
use std::io::{Read, Write};
use std::{fs, path::Path};
use tokio::sync::MutexGuard;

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

pub fn add_self_to_account_chain(
    swarm: &mut Swarm,
    mut blockchain: MutexGuard<Blockchain>,
) -> Result<()> {
    let identity = swarm.keypair.signing_key.verifying_key().to_bytes().into();
    can_be_added_to_account_chain(
        identity,
        blockchain.get_ledger(),
        blockchain.get_account_chain(),
    )?;

    let account_chain = blockchain.get_account_chain_mut();
    let new_row = account_chain.new_row(identity)?.unwrap();

    tracing::debug!("adding self account row {:?}", new_row);

    let msg = PeerToPeerMessage {
        sender_pubkey: new_row.public_key,
        message: PeerToPeerMessageKind::AccountRowForSignature(new_row),
    };

    let peers = get_account_chain_next_witnesses(account_chain, identity)?;

    for peer in peers {
        let msg_id = swarm
            .behaviour_mut()
            .request_response
            .send_request(&peer.as_libp2p_peer_id(), msg.clone());
        tracing::trace!(
            "Outbound request id for adding self to account chain for peer {}: {msg_id}",
            peer.as_libp2p_peer_id()
        )
    }
    Ok(())
}

pub fn can_be_added_to_account_chain(
    identity: PublicKey,
    ledger: &Ledger,
    account_chain: &AccountChain,
) -> Result<()> {
    let has_trx = ledger.contains_account(identity);
    if !has_trx {
        bail!("account doesn't have transactions")
    }

    let already_in_chain = account_chain.has(&identity)?;
    if already_in_chain {
        bail!("account already exists in the chain")
    }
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

    let range = (0..=last_account.id_in_group).collect::<Vec<_>>();
    if range.is_empty() {
        tracing::debug!("not enough peers in account_chain: {chain:?}");
        bail!("not enough peers to choose from")
    }

    get_next_witnesses(chain, seed, witness_count_to_choose, range, identity)
}

pub fn get_trx_chain_next_witnesses<'a>(
    account_chain: &'a AccountChain,
    trx_chain: &'a TrxChain,
    identity: PublicKey,
) -> Result<Vec<AccountRow>> {
    tracing::debug!(
        "getting next witnesses according to {}'s chain",
        serde_json::to_string(&trx_chain.owner).unwrap()
    );
    let accounts = account_chain.accounts();
    tracing::debug!(
        "getting next witnesses among accounts: {:?}",
        accounts
            .iter()
            .map(|a| serde_json::to_string(&a.public_key).unwrap())
            .collect::<Vec<_>>()
    );

    let Some(last_account) = accounts.last() else {
        bail!("empty account chain");
    };

    // TODO: should we consider for received transactions?
    let Some(last_trx) = trx_chain.get_last() else {
        bail!("empty trx chain");
    };

    tracing::debug!("next witnesses: last_account: {last_account}, last_trx: {last_trx:?}");
    let range = (0..=last_account.id_in_group).collect::<Vec<_>>();
    if range.is_empty() {
        tracing::debug!("not enough peers in account_chain: {account_chain:?}");
        bail!("not enough peers to choose from")
    }

    let seed = last_trx.hash.clone().unwrap().low_u64();

    get_next_witnesses(account_chain, seed, 1, range, identity)
}
