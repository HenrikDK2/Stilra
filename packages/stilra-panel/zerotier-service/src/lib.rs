//! Local ZeroTier service control, systemd unit watcher, netlink neighbors, and live worker.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub use panel_zerotier_model::{
    Command, Device, Health, MAX_CHARS, MetricsUnavailable, Name, Network, NicknameError, Peer,
    Peers, Presence, Reach, Smb, Snapshot, Source, Via, Watch, accepts, typed, valid_id,
};
use panel_zerotier_model::{cache, clock, mac, members, metrics, names, nicknames, parse};

#[doc(hidden)]
pub mod bench_api;
mod live;
mod local;
mod neighbors;
mod probe;
mod revive;
mod rtnl;
mod session;
#[cfg(test)]
mod tests;
mod units;
mod worker;

pub use worker::{Handle, watch};
