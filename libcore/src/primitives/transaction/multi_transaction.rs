use anyhow::{bail, Result};
use primitive_types::U256;
use serde::{Deserialize, Serialize};

use crate::{common::get_next_witnesses, primitives::AccountChain};

use super::{Transaction, TrxChain};

#[derive(Debug, Clone, Serialize, Deserialize, Eq)]
pub struct MultiTransaction {
    /// The ID of a `MultiTransaction`
    pub id: U256,

    /// The transactions vector of a `MultiTransaction`
    pub trxs: Vec<Transaction>,
}

impl PartialEq for MultiTransaction {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl MultiTransaction {
    pub fn new(trxs: &[Transaction]) -> Self {
        Self {
            // TODO: do not unwrap
            id: trxs
                .iter()
                .fold(0.into(), |acc, t| acc ^ t.hash.clone().unwrap().into()),
            trxs: trxs.to_vec(),
        }
    }
    pub fn verify_single_trx_with_fee_and_reward_before_sign(
        &self,
        account_chain: &AccountChain,
        sender_trx_chain: Option<&TrxChain>,
    ) -> Result<()> {
        let mut payment_pass = false;
        let mut fee_pass = false;
        let mut rewards_pass = false;
        let mut rewards_count = 0;

        if sender_trx_chain.is_none() {
            bail!("sender's transaction chain not available");
        }
        let sender_trx_chain = sender_trx_chain.unwrap();
        let Some(last_trx) = sender_trx_chain.get_last() else {
            bail!("empty trx chain");
        };
        let accounts = account_chain.accounts();
        let Some(last_account) = accounts.last() else {
            bail!("empty account chain");
        };

        let seed = last_trx.hash.clone().unwrap().low_u64();
        let range = (0..=last_account.id_in_group).collect::<Vec<_>>();
        let witnesses = get_next_witnesses(account_chain, seed, 1, range, sender_trx_chain.owner)?;
        let witnesses_count = witnesses.len();

        let mut fee_transaction: Option<&Transaction> = None;
        let mut payment_transaction: Option<&Transaction> = None;

        for trx in self.trxs.iter() {
            trx.witness_verify_before_sign(Some(sender_trx_chain))?;
            match trx.kind {
                super::Kind::Payment => {
                    if payment_pass {
                        return Err(anyhow::Error::msg(
                            "payment check failed: only single payments are supported at the moment",
                        ));
                    }
                    payment_pass = true;
                    payment_transaction = Some(trx);
                }
                super::Kind::Fee => {
                    if fee_pass {
                        return Err(anyhow::Error::msg(
                            "fee check failed: only single payments are supported at the moment",
                        ));
                    }
                    fee_pass = true;
                    fee_transaction = Some(trx);
                }
                super::Kind::Reward => {
                    if rewards_pass {
                        return Err(anyhow::Error::msg(
                            "rewards check failed: only single payments are supported at the moment",
                        ));
                    }
                    rewards_count += 1;
                    if rewards_count == witnesses_count {
                        rewards_pass = true;
                    }
                }
            }
        }
        if !fee_pass {
            bail!("fee trx verification failed")
        }
        if !payment_pass {
            bail!("payment trx verification failed")
        }
        if !rewards_pass {
            bail!("rewards trxs verification failed")
        }

        let transfer_amount =
            payment_transaction.unwrap().inner.amount + fee_transaction.unwrap().inner.amount;

        if sender_trx_chain.get_balance() < transfer_amount {
            bail!("insufficient sender balance for payment with fee")
        }

        tracing::debug!("verified single trx with fee and reward before sign");
        dbg!(format!(
            "verified single trx with fee and reward before sign"
        ));

        Ok(())
    }
    pub fn verify(
        &self,
        account_chain: &AccountChain,
        sender_trx_chain: Option<&TrxChain>,
    ) -> Result<()> {
        let Some(first_trx) = self.trxs.first() else {
            bail!("empty MultiTransaction received");
        };
        let mtrx_time = first_trx.inner.timestamp.clone();
        let chain = AccountChain::new(
            account_chain
                .accounts()
                .into_iter()
                .take_while(|a| a.timestamp < mtrx_time)
                .collect(),
        );
        self.verify_single_trx_with_fee_and_reward_before_sign(&chain, sender_trx_chain)?;
        for trx in self.trxs.iter() {
            trx.verify(&chain, sender_trx_chain)?
        }
        Ok(())
    }
}
