//! `wp_security_context_v1` lives in `wm_dispatch_base`; its tests need the compositor.

pub(crate) use wm_dispatch_base::security_context::{BASE, register, security_ready, unrestricted};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_dispatch_base::security_context::{Pending, listen_sandboxed, sandbox};

#[cfg(feature = "unit-tests")]
mod tests;
