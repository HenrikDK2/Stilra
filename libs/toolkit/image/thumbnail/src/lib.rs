//! Cropped and aspect-fit thumbnails with an optional persistent cache.
#![forbid(unsafe_code)]

use stilra_image_api::{Error, Image, JPEG_SOI, PNG_SIGNATURE, dimensions};
use stilra_image_decode::{
    JpegScale, decode, decode_jpeg, ico, jpeg_metadata, png, source_size, webp,
};

pub mod thumbnail;
