//! Source pixels and a bounded cache of output-sized icon rasters.
#![forbid(unsafe_code)]

mod load;
mod pixel_icon;
pub use load::{Raster, decode, load, load_stamped};
pub use pixel_icon::{PixelIcon, straight_argb};
