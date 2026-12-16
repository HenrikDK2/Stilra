//! SIMD pixel kernels: colour conversion rows (SDR, HDR/PQ, 3D LUT), bilinear
//! resampling, the premultiplied ARGB blends used by capture and the raster (solid and
//! through a coverage mask), and the toast fade.
//!
//! Split from `stilra-sys` so crates that only need system interfaces build without them.
//! Kept apart from `stilra-color` because that crate forbids `unsafe_code` and these
//! kernels use AVX2 intrinsics over raw pointers.
#![expect(
    unsafe_code,
    reason = "This crate owns the SIMD pixel kernels that load and store through raw pointers."
)]

#[cfg(not(target_arch = "x86_64"))]
compile_error!("stilra-sys-pixels implements x86_64 SIMD kernels");

pub mod bilinear;
pub mod blend;
pub mod color;
pub mod color_hdr;
pub mod color_lut;
pub mod coverage;
pub mod fade;
pub mod row_hash;
pub mod solid;
