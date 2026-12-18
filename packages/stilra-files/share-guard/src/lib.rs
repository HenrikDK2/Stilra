//! Network exposure for Stilra's SMB sharing. The guard computes which links
//! may reach shared folders, keeps the firewall sets current, follows Samba's
//! sign-in audit for lockouts and bans, and checks each share connection.
//! Every module here is pure; the daemon owns the I/O.
#![forbid(unsafe_code)]

pub mod anchor;
pub mod audit;
pub mod check;
pub mod defense;
pub mod firewall;
pub mod limits;
pub use stilra_samba_admin::local_api;
pub mod notice;
pub mod pairs;
pub mod refusal;
pub mod runtime;
pub mod zerotier;
