//! A premultiplied ARGB colour over a row of pixels: each channel becomes
//! `color + round(channel * inverse / 255)`, rounded exactly as
//! `(t + (t >> 8)) >> 8` with `t = channel * inverse + 128`, eight pixels per AVX2 step.

use core::arch::x86_64::*;

/// One pixel under `color`, whose alpha is `255 - inverse`.
pub fn over_pixel(pixel: u32, color: u32, inverse: u8) -> u32 {
    const LANES: u32 = 0x00ff_00ff;
    let scale = |pair: u32| {
        let product = (pair & LANES) * u32::from(inverse) + 0x0080_0080;
        ((product + ((product >> 8) & LANES)) >> 8) & LANES
    };

    color.wrapping_add(scale(pixel) | (scale(pixel >> 8) << 8))
}

/// Blend `color`, whose alpha is `255 - inverse`, over every pixel of `dst`. Every colour
/// channel must be at most its alpha, so no channel sum carries.
pub fn over(dst: &mut [u32], color: u32, inverse: u8) {
    let done = if dst.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (blocks, _) = dst.as_chunks_mut::<8>();
        // SAFETY: AVX2 was detected.
        unsafe { over_blocks(blocks, color, inverse) };
        blocks.len() * 8
    } else {
        0
    };

    for pixel in &mut dst[done..] {
        *pixel = over_pixel(*pixel, color, inverse);
    }
}

/// # Safety
///
/// The CPU must support AVX2.
#[target_feature(enable = "avx2")]
unsafe fn over_blocks(blocks: &mut [[u32; 8]], color: u32, inverse: u8) {
    let low = _mm256_set1_epi16(0xff);
    let inverse = _mm256_set1_epi16(i16::from(inverse));
    let color = _mm256_set1_epi32(color as i32);

    for block in blocks {
        let ptr: *mut __m256i = block.as_mut_ptr().cast();
        // SAFETY: the block is 32 bytes for the unaligned load and store.
        unsafe {
            let pixels = _mm256_loadu_si256(ptr);
            let blue_red = scale(_mm256_and_si256(pixels, low), inverse);
            let green_alpha = scale(_mm256_srli_epi16::<8>(pixels), inverse);
            let under = _mm256_or_si256(blue_red, _mm256_slli_epi16::<8>(green_alpha));
            _mm256_storeu_si256(ptr, _mm256_add_epi32(color, under));
        }
    }
}

/// Sixteen-bit lanes of one channel each, multiplied by `inverse` and rounded.
#[target_feature(enable = "avx2")]
#[inline]
fn scale(lanes: __m256i, inverse: __m256i) -> __m256i {
    let t = _mm256_add_epi16(_mm256_mullo_epi16(lanes, inverse), _mm256_set1_epi16(128));
    _mm256_srli_epi16::<8>(_mm256_add_epi16(t, _mm256_srli_epi16::<8>(t)))
}

#[cfg(test)]
mod tests;
