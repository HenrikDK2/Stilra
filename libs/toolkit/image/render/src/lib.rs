//! Filtered resampling, background placement and blur.
#![forbid(unsafe_code)]

use stilra_image_api::{Error, Image, Mode, dimensions, spawn_worker};
mod backdrop_blur;
mod scale;
pub use backdrop_blur::BackdropBlur;
#[cfg(feature = "slideshow")]
pub use scale::render_owned;
pub use scale::{render, render_with_workers};
