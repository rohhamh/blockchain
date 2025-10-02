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

#[cfg(test)]
mod tests {
    use super::*;
    use libcore::primitives::{
        transaction::{Transaction, TrxData, Version},
        TrxChain,
    };
    use std::fs;

    #[tokio::test]
    async fn test_get_keypair() {
        let dir = tmpdir::TmpDir::new("blockchain-dev-testdir").await.unwrap();
        let data_dir = dir.to_path_buf();
        let data_dir = data_dir.to_str().unwrap();

        // 1. Test key generation when no key exists
        let keypair1 = get_keypair(data_dir).unwrap();
        let key_path = Path::new(data_dir).join("account.key");
        assert!(fs::metadata(&key_path).is_ok());

        // 2. Test key recovery when a key already exists
        let keypair2 = get_keypair(data_dir).unwrap();
        assert_eq!(keypair1.u256_pubkey(), keypair2.u256_pubkey());

        dir.close().await.unwrap();
    }

    fn sample_transaction(sender: PublicKey, recipient: PublicKey) -> Transaction {
        let mut trx = Transaction::new_with_tx_data(TrxData {
            version: Version::One,
            nonce: 0,
            amount: 100,
            recipient,
            prev_trx: None,
            timestamp: Default::default(),
            data: None,
        });
        trx.sender = Some(sender);
        trx.hash().unwrap();
        trx
    }

    #[test]
    fn test_can_be_added_to_account_chain() {
        let mut ledger = Ledger::new();
        let mut account_chain = AccountChain::new(vec![]);
        let keypair = keypair::generate_keypair();
        let identity = keypair.u256_pubkey();

        // 1. Account can be added
        let trx = sample_transaction(identity, keypair::generate_keypair().u256_pubkey());
        ledger.add_transactions(trx).unwrap();
        assert!(can_be_added_to_account_chain(identity, &ledger, &account_chain).is_ok());

        // 2. Account cannot be added (already in chain)
        let acc = account_chain.new_row(identity).unwrap().unwrap();
        account_chain.add(acc).unwrap();
        assert!(can_be_added_to_account_chain(identity, &ledger, &account_chain).is_err());
        assert_eq!(
            can_be_added_to_account_chain(identity, &ledger, &account_chain)
                .unwrap_err()
                .to_string(),
            "account already exists in the chain"
        );

        // 3. Account cannot be added (no transactions)
        let keypair2 = keypair::generate_keypair();
        let identity2 = keypair2.u256_pubkey();
        let account_chain2 = AccountChain::new(vec![]);
        assert!(can_be_added_to_account_chain(identity2, &ledger, &account_chain2).is_err());
        assert_eq!(
            can_be_added_to_account_chain(identity2, &ledger, &account_chain2)
                .unwrap_err()
                .to_string(),
            "account doesn't have transactions"
        );
    }

    #[test]
    fn test_get_account_chain_next_witnesses() {
        let mut account_chain = AccountChain::new(vec![]);
        let keypair = keypair::generate_keypair();
        let identity = keypair.u256_pubkey();

        // 1. Empty account chain
        assert!(get_account_chain_next_witnesses(&account_chain, identity).is_err());
        assert_eq!(
            get_account_chain_next_witnesses(&account_chain, identity)
                .unwrap_err()
                .to_string(),
            "empty account chain"
        );

        // 2. Not enough peers
        account_chain.new_row(identity).unwrap();
        let account = account_chain.new_row(identity).unwrap().unwrap();
        let add_account_result = account_chain.add(account);
        assert!(
            add_account_result.is_ok(),
            "add_account_failed: {}",
            add_account_result.unwrap_err(),
        );

        assert!(get_account_chain_next_witnesses(&account_chain, identity).is_err());
        assert_eq!(
            get_account_chain_next_witnesses(&account_chain, identity)
                .unwrap_err()
                .to_string(),
            "range empty after removing the sender"
        );

        // 3. Enough peers
        let keypair2 = keypair::generate_keypair();
        let identity2 = keypair2.u256_pubkey();
        let account = account_chain.new_row(identity2).unwrap().unwrap();
        let add_account_result = account_chain.add(account);
        assert!(
            add_account_result.is_ok(),
            "add_account_failed: {}",
            add_account_result.unwrap_err(),
        );
        let next_witnesses_result = get_account_chain_next_witnesses(&account_chain, identity);
        assert!(
            next_witnesses_result.is_ok(),
            "expected to get next witnesses: {}",
            next_witnesses_result.unwrap_err(),
        );
        let witnesses = get_account_chain_next_witnesses(&account_chain, identity).unwrap();
        assert_eq!(witnesses.len(), 1);
        assert_ne!(witnesses[0].public_key, identity);

        // 4. Deterministic check
        let keypair3 = keypair::generate_keypair();
        let identity3 = keypair3.u256_pubkey();
        let account = account_chain.new_row(identity3).unwrap().unwrap();
        account_chain.add(account).unwrap();

        let keypair4 = keypair::generate_keypair();
        let identity4 = keypair4.u256_pubkey();
        let account = account_chain.new_row(identity4).unwrap().unwrap();
        account_chain.add(account).unwrap();

        let witnesses1 = get_account_chain_next_witnesses(&account_chain, identity).unwrap();
        let witnesses2 = get_account_chain_next_witnesses(&account_chain, identity).unwrap();
        assert_eq!(witnesses1[0].public_key, witnesses2[0].public_key);
        assert_ne!(witnesses1[0].public_key, identity);

        // 5. Seed change check
        let keypair5 = keypair::generate_keypair();
        let identity5 = keypair5.u256_pubkey();
        let account = account_chain.new_row(identity5).unwrap().unwrap();
        account_chain.add(account).unwrap();
        for _ in 0..1000 {
            let account = account_chain
                .new_row(keypair::generate_keypair().u256_pubkey())
                .unwrap()
                .unwrap();
            account_chain.add(account).unwrap();
        }

        let witnesses3 = get_account_chain_next_witnesses(&account_chain, identity).unwrap();
        let witnesses3_2 = get_account_chain_next_witnesses(&account_chain, identity).unwrap();
        assert_ne!(witnesses2[0].public_key, witnesses3[0].public_key);
        assert_eq!(witnesses3[0].public_key, witnesses3_2[0].public_key);
        assert_ne!(witnesses3[0].public_key, identity);
    }

    #[test]
    fn test_get_trx_chain_next_witnesses() {
        let mut account_chain = AccountChain::new(vec![]);
        let mut trx_chain = TrxChain::new(keypair::generate_keypair().u256_pubkey(), vec![]);
        let keypair = keypair::generate_keypair();
        let identity = keypair.u256_pubkey();

        // 1. Empty account chain
        assert!(get_trx_chain_next_witnesses(&account_chain, &trx_chain, identity).is_err());
        assert_eq!(
            get_trx_chain_next_witnesses(&account_chain, &trx_chain, identity)
                .unwrap_err()
                .to_string(),
            "empty account chain"
        );

        // 2. Empty trx chain
        let acc = account_chain.new_row(identity).unwrap().unwrap();
        account_chain.add(acc).unwrap();
        assert!(get_trx_chain_next_witnesses(&account_chain, &trx_chain, identity).is_err());
        assert_eq!(
            get_trx_chain_next_witnesses(&account_chain, &trx_chain, identity)
                .unwrap_err()
                .to_string(),
            "empty trx chain"
        );

        // 3. Not enough peers
        let trx = sample_transaction(identity, keypair::generate_keypair().u256_pubkey());
        trx_chain.push(trx).unwrap();
        assert!(get_trx_chain_next_witnesses(&account_chain, &trx_chain, identity).is_err());
        assert_eq!(
            get_trx_chain_next_witnesses(&account_chain, &trx_chain, identity)
                .unwrap_err()
                .to_string(),
            "range empty after removing the sender"
        );

        // 4. Enough peers
        let keypair2 = keypair::generate_keypair();
        let identity2 = keypair2.u256_pubkey();
        let acc = account_chain.new_row(identity2).unwrap().unwrap();
        account_chain.add(acc).unwrap();
        let witnesses = get_trx_chain_next_witnesses(&account_chain, &trx_chain, identity).unwrap();
        assert_eq!(witnesses.len(), 1);
        assert_ne!(witnesses[0].public_key, identity);
    }
}
