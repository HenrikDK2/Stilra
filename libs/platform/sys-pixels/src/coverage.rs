//! A premultiplied ARGB colour over a row of pixels through a coverage mask: per channel
//! `min(source + round(channel * (255 - source alpha) / 255), 255)` with `source` the
//! colour channel times the pixel's coverage, rounded `(t + 1 + (t >> 8)) >> 8` with
//! `t = product + 127`, eight pixels per AVX2 step.

use core::arch::x86_64::*;

/// One pixel under `color` scaled by `coverage`.
pub fn over_pixel(pixel: u32, color: u32, coverage: u8) -> u32 {
    let scale = |value: u32, factor: u32| (value * factor + 127) / 255;
    let coverage = u32::from(coverage);
    let inverse = 255 - scale(color >> 24, coverage);
    let mut blended = 0;

    for shift in [0, 8, 16, 24] {
        let source = scale((color >> shift) & 255, coverage);
        let under = scale((pixel >> shift) & 255, inverse);
        blended |= (source + under).min(255) << shift;
    }

    blended
}

/// Blend `color` scaled by each pixel's `coverage` over `dst`; zero coverage keeps a pixel.
pub fn over(dst: &mut [u32], color: u32, coverage: &[u8]) {
    let len = dst.len().min(coverage.len());
    let done = if len >= 8 && std::is_x86_feature_detected!("avx2") {
        let (blocks, _) = dst[..len].as_chunks_mut::<8>();
        let (masks, _) = coverage.as_chunks::<8>();
        // SAFETY: AVX2 was detected.
        unsafe { over_blocks(blocks, color, masks) };
        blocks.len() * 8
    } else {
        0
    };

    for (pixel, &alpha) in dst[done..len].iter_mut().zip(&coverage[done..]) {
        *pixel = over_pixel(*pixel, color, alpha);
    }
}

/// # Safety
///
/// The CPU must support AVX2.
#[target_feature(enable = "avx2")]
unsafe fn over_blocks(blocks: &mut [[u32; 8]], color: u32, masks: &[[u8; 8]]) {
    let zero = _mm256_setzero_si256();
    let color = _mm256_unpacklo_epi8(_mm256_set1_epi32(color as i32), zero);
    // Each pixel's coverage in all four of its bytes, the order of the loaded pixels.
    let spread = _mm256_setr_epi8(
        0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, //
        4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 7, 7, 7, 7,
    );

    for (block, mask) in blocks.iter_mut().zip(masks) {
        let ptr: *mut __m256i = block.as_mut_ptr().cast();
        // SAFETY: the block is 32 bytes for the unaligned load and store.
        unsafe {
            let pixels = _mm256_loadu_si256(ptr);
            let mask = _mm256_set1_epi64x(i64::from_le_bytes(*mask));
            let mask = _mm256_shuffle_epi8(mask, spread);
            let low = blend(
                _mm256_unpacklo_epi8(pixels, zero),
                color,
                mask_lanes(mask, false),
            );
            let high = blend(
                _mm256_unpackhi_epi8(pixels, zero),
                color,
                mask_lanes(mask, true),
            );
            _mm256_storeu_si256(ptr, _mm256_packus_epi16(low, high));
        }
    }
}

/// The coverage bytes of the pixels an unpack of the same half puts in 16-bit lanes.
#[target_feature(enable = "avx2")]
#[inline]
fn mask_lanes(mask: __m256i, high: bool) -> __m256i {
    let zero = _mm256_setzero_si256();
    if high {
        _mm256_unpackhi_epi8(mask, zero)
    } else {
        _mm256_unpacklo_epi8(mask, zero)
    }
}

/// Two pixels per 128-bit half in 16-bit lanes, blended under `color` times `coverage`.
#[target_feature(enable = "avx2")]
#[inline]
fn blend(pixels: __m256i, color: __m256i, coverage: __m256i) -> __m256i {
    let alpha = _mm256_setr_epi8(
        6, 7, 6, 7, 6, 7, 6, 7, 14, 15, 14, 15, 14, 15, 14, 15, //
        6, 7, 6, 7, 6, 7, 6, 7, 14, 15, 14, 15, 14, 15, 14, 15,
    );
    let source = scale(color, coverage);
    let inverse = _mm256_sub_epi16(_mm256_set1_epi16(255), _mm256_shuffle_epi8(source, alpha));
    let sum = _mm256_add_epi16(source, scale(pixels, inverse));
    _mm256_min_epu16(sum, _mm256_set1_epi16(255))
}

/// Lane products rounded to a division by 255.
#[target_feature(enable = "avx2")]
#[inline]
pub(crate) fn scale(lanes: __m256i, factor: __m256i) -> __m256i {
    let t = _mm256_add_epi16(_mm256_mullo_epi16(lanes, factor), _mm256_set1_epi16(127));
    let t = _mm256_add_epi16(
        t,
        _mm256_add_epi16(_mm256_set1_epi16(1), _mm256_srli_epi16::<8>(t)),
    );
    _mm256_srli_epi16::<8>(t)
}

#[cfg(test)]
mod tests;
