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

use crate::{api, cli, mine, network, NodeContext};
use libcore::{
    crypto::keypair::{self, Keypair},
    encode::serialize,
    types::{block::Block, blockchain::Blockchain, Message, Transaction},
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
            .expect("http-server failed to listen on given host and port");
        println!("HTTP server listening on {}", endpoint);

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
                println!("created directory {}", parent.to_string_lossy());
            }
        }
        let keypair = keypair::generate_keypair();
        let mut key_file = fs::File::create_new(key_path)?;
        println!("new key generated {}", keypair.verifying_key.to_bytes().encode_hex::<String>());
        key_file.write_all(keypair.signing_key.as_bytes())?;
        return Ok(keypair);
    }
    let mut key_file = fs::File::open(key_path.clone())?;
    assert_eq!(key_file.metadata()?.len(), 32);
    let mut key_bytes: [u8; 32] = [0; 32];
    let _ = key_file.read_exact(&mut key_bytes);
    println!("recovered key from {}, key: {:?}", data_dir, key_bytes.encode_hex::<String>());
    Ok(Keypair::from_bytes(key_bytes))
}

pub async fn bootstrap(args: cli::Args) -> Result<(), Box<dyn Error>> {
    let (txpool_tx, txpool_rx) = mpsc::channel::<Transaction>(32);
    let (miner_tx, mut miner_rx) = mpsc::channel::<Block>(32);

    let mut node = NodeContext::new(args.network, txpool_tx.clone(), get_keypair(args.data_dir)?)?;

    let _ = node.setup_swarm(args.listen_address, args.port);

    let mut http_server = node
        .setup_http_client(args.http_listen_address, args.http_listen_port)
        .await;

    let mut miner_handle = tokio::spawn(mine::mine(
        node.blockchain.clone(),
        txpool_rx,
        miner_tx,
        node.txpool.clone(),
    ));

    let mut api_rx = node.api_channels.1;

    loop {
        select! {
            event = node.swarm.select_next_some() => node.swarm.handle_event(event).await,
            msg = api_rx.recv() => if let Some(message) = msg {
                let result = api::validate::validate_api_message(&message);
                if let Err(error) = result {
                    println!("invalid message {:?}", message);
                    let _ = message.message_channel.send(Err(error));
                    continue;
                }
                let result: Result<(), Box<dyn Error + Send + Sync>> = match message.message {
                    api::types::Message::MakeTransaction(api_tx) => {
                        let mut tx = Transaction::new(api_tx.into(), None, None, None);
                        if let Err(error) = tx.sign_and_update_and_set_sender(&mut node.keypair) {
                            return Err(Box::from(error.to_string()))
                        }
                        if let Err(error) = tx.hash() { return Err(Box::from(error.to_string())) }
                        let to_publish = match serialize(&Message::Transaction(tx.clone())) {
                            Ok(val) => val,
                            Err(err) => { return Err(err) },
                        };
                        match node.swarm.publish(&node.net, &to_publish) {
                            Ok(_) => {
                                    let _ = txpool_tx.send(tx).await;
                                    Ok(())
                                },
                            Err(err) => Err(err.into()),
                        }
                    },
                    api::types::Message::String(_) => todo!(),
                };
                let _ = message.message_channel.send(result);
            },
            msg = miner_rx.recv() => if let Some(message) = msg {
                let to_publish = match serialize(&Message::Block(message)) {
                    Ok(val) => val,
                    Err(err) => { return Err(err) },
                };
                let _ = node.swarm.publish(&node.net, &to_publish);
            },
            server_result = &mut http_server => {
                match server_result {
                    Ok(_) => println!("Graceful exit of HTTP server"),
                    Err(e) => panic!("HTTP server panic {e:?}"),
                }
                break;
            },
            miner_result = &mut miner_handle => {
                match miner_result {
                    Ok(_) => println!("Miner clean exit"),
                    Err(e) => panic!("Miner error {e}"),
                }
                break;
            }
        }
    }
    Err("App exited".into())
}
