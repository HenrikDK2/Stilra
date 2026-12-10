//! Compositor outputs and their scale: logical <-> physical conversion, surface
//! placement and resampling, the output list geometry, and applying configured
//! scales. A leaf below `wm`: no `wm` types and no `State`; `wm` builds an
//! [`apply::ScaleContext`] from the fields it owns and calls in.

#![forbid(unsafe_code)]

pub mod apply;
pub mod outputs;
pub mod scale;
