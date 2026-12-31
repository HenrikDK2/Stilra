//! Pure network-exposure policy for Stilra's SMB sharing: link computation,
//! firewall set generation, Samba sign-in audit parsing, lockout/ban defense,
//! router anchor verification, and per-connection checks. No I/O lives here;
//! `stilra-share-guard` owns the daemon, CLI, and system integration.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(test, allow(clippy::unwrap_used, reason = "tests assert via unwrap"))]

pub mod anchor;
pub mod audit;
pub mod check;
pub mod defense;
pub mod error;
pub mod firewall;
pub mod limits;
pub mod notice;
pub mod pairs;
pub mod refusal;
pub mod runtime;
pub mod zerotier;

pub use error::PolicyError;
