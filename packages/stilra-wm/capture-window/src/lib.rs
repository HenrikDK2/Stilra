//! What a capture source shows: where it lands on the desktop, and a toplevel's
//! surface tree composited off screen.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod composite;
pub mod source;
pub mod tree;
pub mod window;
