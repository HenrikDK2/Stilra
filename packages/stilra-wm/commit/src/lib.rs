//! Surface commit behaviour over `State` and `Surface`: color, color representation, viewport damage and content hints.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod color;
pub mod hints;
pub mod pad;
pub mod representation;
pub mod viewport;
