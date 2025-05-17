pub mod publish_message;
pub mod request_response;

use std::sync::Arc;

use libcore::{
    encode,
    primitives::{Blockchain, MultiTransaction, PublishMessage},
};
use libp2p::{gossipsub, mdns, swarm::SwarmEvent};
use tokio::sync::{mpsc::Sender, Mutex};

use crate::network::p2p::{BehaviourEvent, Swarm};

pub async fn handle_event(
    swarm: &mut Swarm,
    blockchain: &mut Arc<Mutex<Blockchain>>,
    event: SwarmEvent<BehaviourEvent>,
    trx_pool: Sender<MultiTransaction>,
) {
    tracing::debug!("new event {:?}", event);
    match event {
        SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns_event)) => match mdns_event {
            mdns::Event::Discovered(list) => {
                for (peer_id, _multiaddr) in list {
                    let behaviour = swarm.behaviour_mut();
                    behaviour.gossipsub.add_explicit_peer(&peer_id);
                    if behaviour.kad.is_enabled() {
                        behaviour
                            .kad
                            .as_mut()
                            .unwrap()
                            .add_address(&peer_id, _multiaddr);
                    }
                }
            }
            mdns::Event::Expired(list) => {
                for (peer_id, _multiaddr) in list {
                    swarm
                        .behaviour_mut()
                        .gossipsub
                        .remove_explicit_peer(&peer_id);
                }
            }
        },
        SwarmEvent::Behaviour(BehaviourEvent::Gossipsub(gossipsub::Event::Message {
            propagation_source: peer_id,
            message_id: id,
            message,
        })) => {
            tracing::debug!("got gossipsub event {peer_id} {id} {message:?}");
            let msg = match encode::deserialize::<PublishMessage>(&message.data) {
                Ok(val) => val,
                Err(err) => {
                    tracing::info!(
                            "Conversion error: {}\nGot message: '{}' with id: {id} from peer: {peer_id}",
                            err,
                            String::from_utf8_lossy(&message.data),
                        );
                    return;
                }
            };
            let mut keypair = swarm.keypair.clone();
            publish_message::handle_publish_message(
                swarm,
                blockchain.clone(),
                msg,
                &mut keypair,
                peer_id,
            )
            .await;
        }
        SwarmEvent::Behaviour(BehaviourEvent::RequestResponse(request_response_event)) => {
            tracing::debug!("got request_response event {request_response_event:?}");
            let topic = swarm.topic.clone();
            let mut keypair = swarm.keypair.clone();
            request_response::handle_request_response_event(
                swarm,
                &topic,
                blockchain.clone(),
                &mut keypair,
                trx_pool.clone(),
                request_response_event,
            )
            .await;
        }
        _ => {
            tracing::debug!("ignoring event: {event:?}")
        }
    }
}
