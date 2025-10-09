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
                    tracing::debug!("adding peer: {}", peer_id);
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
                    tracing::debug!("peer expired: {}", peer_id);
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
        SwarmEvent::ConnectionEstablished {
            peer_id,
            connection_id,
            ..
        } => {
            tracing::debug!("connection {connection_id} to {peer_id} established")
        }
        SwarmEvent::ConnectionClosed {
            peer_id,
            connection_id,
            cause,
            ..
        } => {
            tracing::debug!("connection {connection_id} to {peer_id} closed, cause: {cause:?}")
        }
        SwarmEvent::IncomingConnection {
            connection_id,
            local_addr,
            send_back_addr,
        } => {
            tracing::debug!("incoming connection {connection_id} from {local_addr} with send_back_addr {send_back_addr}")
        }
        SwarmEvent::IncomingConnectionError {
            connection_id,
            local_addr,
            send_back_addr,
            error,
        } => {
            tracing::debug!("incoming connection {connection_id} from {local_addr} with send_back_addr {send_back_addr} error: {error}")
        }
        SwarmEvent::OutgoingConnectionError {
            connection_id,
            peer_id,
            error,
        } => {
            tracing::debug!("outgoing connection {connection_id} to {peer_id:?} error: {error}")
        }
        SwarmEvent::NewListenAddr {
            listener_id,
            address,
        } => {
            tracing::debug!("new listen address {address}, id: {listener_id}")
        }
        SwarmEvent::ExpiredListenAddr {
            listener_id,
            address,
        } => {
            tracing::debug!("expired listen address {address}, id: {listener_id}")
        }
        SwarmEvent::ListenerClosed {
            listener_id,
            addresses,
            reason,
        } => {
            tracing::debug!(
                "closed listen addresses {addresses:?}, id: {listener_id}, reason: {reason:?}"
            )
        }
        SwarmEvent::ListenerError { listener_id, error } => {
            tracing::debug!("listener {listener_id} error: {error}")
        }
        SwarmEvent::Dialing {
            peer_id,
            connection_id,
        } => {
            tracing::debug!("dialing peer {peer_id:?} error, connection_id: {connection_id}")
        }
        SwarmEvent::NewExternalAddrCandidate { address } => {
            tracing::debug!("new external address candidate: {address}")
        }
        SwarmEvent::ExternalAddrConfirmed { address } => {
            tracing::debug!("external address confirmed: {address}")
        }
        SwarmEvent::ExternalAddrExpired { address } => {
            tracing::debug!("external address expired: {address}")
        }
        SwarmEvent::NewExternalAddrOfPeer { peer_id, address } => {
            tracing::debug!("new external address for peer {peer_id}: {address}")
        }
        _ => {
            tracing::warn!("unhandled gossipevent: {event:?}")
        }
    }
}
