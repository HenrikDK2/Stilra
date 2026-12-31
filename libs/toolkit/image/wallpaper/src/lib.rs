//! Shared wallpaper publication, playback and rendering.
#![forbid(unsafe_code)]

pub use stilra_image_api::Image;
#[cfg(feature = "slideshow")]
use stilra_image_api::{Error, JPEG_SOI, Mode};
#[cfg(feature = "slideshow")]
use stilra_image_decode::{JpegScale, decode, decode_jpeg, pnm, source_size, webp};
#[cfg(feature = "slideshow")]
use stilra_image_render::{BackdropBlur, render};

#[cfg(feature = "slideshow")]
mod pictures;
#[cfg(feature = "slideshow")]
mod playlist;
pub mod published;
pub mod shown;
#[cfg(feature = "slideshow")]
pub use pictures::Pictures;
#[cfg(feature = "slideshow")]
pub use playlist::{Playlist, PlaylistError};
#[cfg(feature = "slideshow")]
pub mod transition;
#[cfg(feature = "slideshow")]
pub mod wallpaper;
