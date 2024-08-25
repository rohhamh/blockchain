pub mod block;
pub mod blockchain;
pub mod transaction;

#[derive(Debug)]
pub enum Message {
    Block(block::Block),
    Transaction(transaction::Transaction),
}
