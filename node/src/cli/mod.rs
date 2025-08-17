mod args;
pub use args::Args;

pub const DEFAULT_LISTEN_ADDRESS: &str = "0.0.0.0";
pub const DEFAULT_LISTEN_PORT: &str = "31001";

pub const DEFAULT_HTTP_LISTEN_ADDRESS: &str = "127.0.0.1";
pub const DEFAULT_HTTP_LISTEN_PORT: &str = "31003";

pub const DEFAULT_NETWORK: &str = "mainnet";

pub const DEFAULT_WITH_KADEMLIA: bool = true;
pub const DEFAULT_WITH_MDNS: bool = false;
pub const DEFAULT_DISABLE_DB: bool = false;

pub const DEFAULT_BOOTNODES: [&str; 1] = [
    "/ip4/51.254.199.6/tcp/49868/p2p/12D3KooWFUDUf41FRVgjd1L9xP7MC4NWjzUkh8zDe5fpbN8fjo12",
];
