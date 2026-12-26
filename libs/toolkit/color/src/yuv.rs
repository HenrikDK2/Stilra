//! Y'CbCr buffers decoded to packed RGB words with integer arithmetic.
//!
//! Decoding is linear in the electrical signal, so no transfer function runs
//! per pixel. Coefficients come from [`ycbcr_to_rgb`](crate::ycbcr_to_rgb) once
//! per decoder, rounded to Q16; rows then run as plain i32 multiply-adds the
//! compiler vectorizes.
//!
//! ```text
//! use stilra_color::{ChromaSiting, YCbCrCoefficients, YCbCrRange};
//! use stilra_color::{YuvDecoder, YuvFormat, YuvImage};
//!
//! // 2x2 NV12: mid gray, limited range.
//! let luma = [125u8; 4];
//! let chroma = [128u8, 128];
//! let image = YuvImage::new(YuvFormat::Nv12, 2, 2, [&luma, &chroma, &[]]);
//! let mut decoder = YuvDecoder::new(
//!     YuvFormat::Nv12,
//!     YCbCrCoefficients::Bt709,
//!     YCbCrRange::Limited,
//!     ChromaSiting::default(),
//! );
//! let mut pixels = [[0u8; 4]; 4];
//! decoder.decode(&image, 0..2, &mut pixels);
//! assert_eq!(u32::from_le_bytes(pixels[0]), 0xFF7F7F7F);
//! ```
mod decode;
mod format;
mod siting;

pub use decode::{DecodeStatus, YuvDecoder, YuvImage};
pub use format::YuvFormat;
pub use siting::{ChromaOffset, ChromaSiting};
