//! Still image decoding, PNG encoding and wallpaper scaling.
//!
//! The encoder and decoders share a single straight-alpha pixel type.
//! ```
//! use stilra_image_api::Image;
//! let pixel = Image { width: 1, height: 1, pixels: vec![0xff112233] };
//! let bytes = stilra_image_encode::Png::encode(&pixel).unwrap();
//! let decoded: stilra_image::Image = stilra_image_decode::decode(&bytes).unwrap();
//! assert_eq!(decoded.pixels, pixel.pixels);
//! ```

#![forbid(unsafe_code)]

pub use stilra_image_api::Mode;
pub use stilra_image_api::PackedPixels;
pub use stilra_image_api::{Error, Image};
pub use stilra_image_decode::ImageMetadata;
pub use stilra_image_decode::Preview;
pub use stilra_image_decode::{Exif, JpegScale, decode_jpeg, jpeg_metadata};
pub use stilra_image_decode::{FORMATS, supported_path};
pub use stilra_image_decode::{decode, decode_within};
pub use stilra_image_encode::{Level, Png};
pub use stilra_image_render::BackdropBlur;
pub use stilra_image_render::{render, render_with_workers};
pub use stilra_image_thumbnail::thumbnail;
#[cfg(feature = "slideshow")]
pub use stilra_image_wallpaper::{Pictures, Playlist, transition, wallpaper};
#[cfg(feature = "published")]
pub use stilra_image_wallpaper::{published, shown};
