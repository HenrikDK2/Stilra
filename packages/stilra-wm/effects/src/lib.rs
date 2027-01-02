//! Window effects data below the renderer: the blur grid, client blur
//! regions, the paint order of a scene and the geometry history that
//! propagates damage through blurred backdrops. A leaf below `wm-gpu` and
//! `wm`: no `wm` types and no `State`; the root's surface type implements
//! [`Stacked`] and supplies [`Geometry`] values.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

mod area;
mod blur;
mod geometry;
mod scene;

pub use area::{BackgroundBlur, REGION_RADIUS};
pub use blur::Grid;
pub use geometry::{Geometry, GeometryMode, History};
pub use scene::{LIFT_MAX, Scene, Stacked};
pub use stilra_scale::Region;
