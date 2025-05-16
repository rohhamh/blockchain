use super::Transaction;

pub struct MultiTransaction {
    pub trxs: Vec<Transaction>,
}
