//! Network exposure for Stilra's SMB sharing. Pure policy modules live in
//! `stilra-share-guard-policy` and are re-exported here; the binary owns the
//! daemon, CLI, and system I/O.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub use stilra_samba_admin::local_api;
pub use stilra_share_guard_policy::*;
