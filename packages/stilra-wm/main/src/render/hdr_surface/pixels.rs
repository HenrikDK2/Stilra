//! The pixel helpers live in `wm-scene`; these tests need the compositor harness.
mod tests;
use super::{sdr_description, shadow_white};
use crate::state::State;
use stilra_color::{ColorDescription, Options, Transform};
