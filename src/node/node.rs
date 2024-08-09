use crate::crypto::keypair::Keypair;

struct Node<T: libp2p::swarm::NetworkBehaviour> {
    swarm: libp2p::Swarm<T>,
    keypair: Keypair,
}
