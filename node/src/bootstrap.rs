use std::{
    collections::BinaryHeap,
    error::Error,
    fs,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};

use hex::ToHex;
use libp2p::futures::StreamExt;
use primitive_types::U256;
use tokio::{
    select,
    sync::{
        mpsc::{self, Sender},
        Mutex,
    },
    task::JoinHandle,
};

use crate::{api, cli, mine, network, NodeContext};
use libcore::{
    crypto::keypair::{self, Keypair},
    encode::serialize,
    primitives::{block::Block, AccountRow, Blockchain, PublishMessage, Transaction},
};

impl NodeContext {
    fn new(
        net: String,
        txpool_tx: Sender<Transaction>,
        mut keypair: Keypair,
    ) -> Result<Self, Box<dyn Error>> {
        let blockchain = Arc::new(Mutex::new(Blockchain::new()));

        Ok(Self {
            blockchain: blockchain.clone(),
            keypair: keypair.clone(),
            api_channels: mpsc::channel(32),
            swarm: network::p2p::Swarm::new(&mut keypair, txpool_tx, blockchain.clone())?,
            net,
            txpool: Arc::new(Mutex::new(BinaryHeap::new())),
        })
    }

    fn setup_swarm(&mut self, listen_address: String, port: String) -> Result<(), Box<dyn Error>> {
        self.swarm.subscribe_to_topic(&self.net)?;
        self.swarm
            .listen_on(format!("/ip4/{}/tcp/{}", listen_address, port).parse()?)?;
        Ok(())
    }

    async fn setup_http_client(
        &mut self,
        http_listen_address: String,
        http_listen_port: String,
    ) -> JoinHandle<()> {
        let endpoint = format!("{}:{}", http_listen_address, http_listen_port);
        let listener = tokio::net::TcpListener::bind(endpoint.clone())
            .await
            .expect("http-server failed to bind to given host and port");
        tracing::info!("HTTP server listening on {}", endpoint);

        tokio::spawn(api::http::start(
            listener,
            self.api_channels.0.clone(),
            self.blockchain.clone(),
        ))
    }
}

fn get_keypair(data_dir: String) -> Result<Keypair, Box<dyn Error>> {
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
            keypair.verifying_key.to_bytes().encode_hex::<String>()
        );
        key_file.write_all(keypair.signing_key.as_bytes())?;
        return Ok(keypair);
    }
    let mut key_file = fs::File::open(key_path.clone())?;
    assert_eq!(key_file.metadata()?.len(), 32);
    let mut key_bytes: [u8; 32] = [0; 32];
    let _ = key_file.read_exact(&mut key_bytes);
    tracing::info!(
        "recovered key from {}, key: {:?}",
        data_dir,
        key_bytes.encode_hex::<String>()
    );
    Ok(Keypair::from_bytes(key_bytes))
}

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let (txpool_tx, txpool_rx) = mpsc::channel::<Transaction>(32);

    let mut node = NodeContext::new(args.network, txpool_tx.clone(), get_keypair(args.data_dir)?)?;

    let _ = node.setup_swarm(args.listen_address, args.port);

    let mut http_server = node
        .setup_http_client(args.http_listen_address, args.http_listen_port)
        .await;

    let (miner_tx, mut miner_rx) = mpsc::channel::<Block>(32);
    let mut miner_handle = tokio::spawn(mine::mine(
        node.blockchain.clone(),
        txpool_rx,
        miner_tx,
        node.txpool.clone(),
    ));

    let mut api_rx = node.api_channels.1;
    let mut interval = tokio::time::interval_at(
        tokio::time::Instant::now() + tokio::time::Duration::from_secs(5),
        tokio::time::Duration::from_secs(5),
    );
    loop {
        let tick = interval.tick();
        tokio::pin!(tick);
        select! {
            _tick = &mut tick => {
                match node.swarm.publish(&node.net, &serialize(&PublishMessage::GetAccountTableSize).unwrap()) {
                    Err(err) => tracing::error!("GetAccountTableSize at tick error: {err}"),
                    Ok(_) => {},
                }
                let mut blockchain = node.blockchain.lock().await;
                let account_table = blockchain.get_account_table();
                let accounts_len = account_table.accounts().len();
                let public_key = node.keypair.verifying_key.as_bytes();
                let public_key: U256 = public_key.into();
                if !account_table.has(&public_key.into()) {
                    // TODO: assign id and group according to blockchain
                    let account_row = AccountRow {
                        group: 0,
                        id_in_group: 0,
                        public_key: public_key.into(),
                        foreign_platform_keys: vec![]
                    };
                    blockchain.get_account_table_mut().add(account_row.clone())?;
                    let msg = PublishMessage::AccountRow(account_row);
                    node.swarm.publish(
                        &node.net,
                        &serialize(&msg).unwrap()
                    )?;
                }
            },
            event = node.swarm.select_next_some() => node.swarm.handle_event(event).await,
            msg = api_rx.recv() => if let Some(message) = msg {
                let result: Result<(), Box<dyn Error + Send + Sync>> = match message.msg {
                    api::Message::MakeTransaction(api_trx) => {
                        if api_trx.recipient.len() != 32 {
                            return Err("invalid recipient address".into())
                        }
                        let mut tx = Transaction::new(api_trx.into(), None, None, None);
                        if let Err(error) = tx.sign_and_update_and_set_sender(&mut node.keypair) {
                            return Err(Box::from(error.to_string()))
                        }
                        if let Err(error) = tx.hash() { return Err(Box::from(error.to_string())) }
                        let to_publish = match serialize(&PublishMessage::Transaction(tx.clone())) {
                            Ok(val) => val,
                            Err(err) => { return Err(err) },
                        };
                        let _ = txpool_tx.send(tx).await;
                        match node.swarm.publish(&node.net, &to_publish) {
                            Ok(_) => {
                                Ok(())
                            },
                            Err(err) => {
                                tracing::info!("Unhandled publish error {}", err);
                                Ok(())
                            },
                        }
                    },
                    api::Message::String(_) => todo!(),
                };
                let _ = message.rsp.send(result);
            },
            msg = miner_rx.recv() => if let Some(message) = msg {
                let to_publish = match serialize(&PublishMessage::Block(message)) {
                    Ok(val) => val,
                    Err(err) => { return Err(err) },
                };
                let _ = node.swarm.publish(&node.net, &to_publish);
            },
            server_result = &mut http_server => {
                match server_result {
                    Ok(_) => tracing::info!("Graceful exit of HTTP server"),
                    Err(e) => panic!("HTTP server panic {e:?}"),
                }
                break;
            },
            miner_result = &mut miner_handle => {
                match miner_result {
                    Ok(_) => tracing::info!("Miner clean exit"),
                    Err(e) => panic!("Miner error {e}"),
                }
                break;
            }
        }
    }
    Err("App exited".into())
}
