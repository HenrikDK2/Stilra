//! `wp_security_context_v1` lives in `wm_dispatch_base`; its tests need the compositor.

pub(crate) use wm_dispatch_base::security_context::{BASE, register, security_ready, unrestricted};
