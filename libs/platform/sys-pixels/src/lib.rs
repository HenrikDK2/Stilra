//! SIMD pixel kernels: colour conversion rows (SDR, HDR/PQ, 3D LUT), bilinear
//! resampling and the premultiplied ARGB blend used by capture.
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
pub mod row_hash;
