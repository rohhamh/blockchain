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
use tokio::{
    select,
    sync::{
        mpsc::{self, Sender},
        Mutex,
    },
    task::JoinHandle,
};

use crate::{api, cli, event_loop, mine, network, NodeContext};
use libcore::{
    crypto::keypair::{self, Keypair},
    encode::serialize,
    primitives::{block::Block, Blockchain, PublishMessage, Transaction, Trx},
};

impl NodeContext {
    fn new(
        net: String,
        txpool_tx: Sender<Transaction>,
        keypair: Keypair,
    ) -> Result<Self, Box<dyn Error>> {
        let blockchain = Arc::new(Mutex::new(Blockchain::new()));

        Ok(Self {
            blockchain: blockchain.clone(),
            keypair: keypair.clone(),
            api_channels: mpsc::channel(32),
            swarm: network::p2p::Swarm::new(
                net.clone().as_str(),
                keypair,
                txpool_tx,
                blockchain.clone(),
            )?,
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
    let mut startup_evloop = event_loop::StartupEventLoop::new(
        &mut node.swarm,
        node.net.clone(),
        node.blockchain.clone(),
        node.keypair.clone(),
    );
    startup_evloop.initiate_node().await?;
    tracing::info!("startup event loop finished, starting main loop");
    loop {
        select! {
            event = node.swarm.select_next_some() => node.swarm.handle_event(event).await,
            msg = api_rx.recv() => if let Some(message) = msg {
                let result: Result<(), Box<dyn Error + Send + Sync>> = match message.command {
                    api::Command::MakeTransaction(api_trx) => {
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
                        let _ = txpool_tx.send(tx.clone()).await;
                        let mut blockchain = node.blockchain.clone().lock_owned().await;
                        let ledger = blockchain.get_ledger_mut();
                        let trxs = ledger.get_transactions(node.keypair.verifying_key.to_bytes().into());
                        let trx = Trx {
                            sender: tx.sender.unwrap(),
                            recipient: tx.inner.recipient,
                            amount: tx.inner.amount,
                            sender_signature: tx.signature.unwrap(),
                            // FIXME: get actual witness signature
                            witness_signature: tx.signature.unwrap(),
                            currency: "default".to_string()
                        };
                        trxs.push(trx);
                        match node.swarm.publish(&node.net, &to_publish) {
                            Ok(_) => Ok(()),
                            Err(err) => {
                                tracing::info!("Unhandled publish error {}", err);
                                Ok(())
                            },
                        }
                    },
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
