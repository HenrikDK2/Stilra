//! Samba management helper. The local service inspection stays with the
//! privileged program. Clients share only the typed requests and records.

#![forbid(unsafe_code)]

pub mod local_api;
pub use stilra_samba_admin_api::{Availability, Error, Export, Network};
pub use stilra_samba_client::*;
