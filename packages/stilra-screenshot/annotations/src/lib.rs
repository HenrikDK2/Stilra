//! Annotation marks, undo/redo history, pixel effects, crop selection,
//! raster shading/blitting, and row-level damage diffing for `stilra-screenshot`.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod annotations;
pub mod damage;
pub mod raster;
pub mod selection;

pub use annotations::{Annotations, HistoryAvailability, Point, Tool};
pub use selection::Selection;
