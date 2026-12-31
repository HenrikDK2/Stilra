//! Neighbor and link parsers shared through `stilra_sys_net::netlink`.
pub(crate) use stilra_sys_net::netlink::{
    DELAY, Neighbor, PROBE, REACHABLE, STALE, link_events, neighbors,
};

/// A neighbor entry on a named interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    pub dev: String,
    pub neighbor: Neighbor,
}
