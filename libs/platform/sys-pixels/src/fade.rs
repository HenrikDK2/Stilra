//! Premultiplied ARGB pixels multiplied by an alpha: the fade of toast cards.
//!
//! Each channel becomes `(c * a + 127) / 255`, rounded exactly as `(t + 1 + (t >> 8)) >> 8`
//! with `t = c * a + 127`, which stays below 65536, so eight pixels fit one AVX2 register
//! as sixteen-bit channel lanes.

use core::arch::x86_64::*;

/// One pixel faded by `alpha`; 255 leaves it unchanged.
pub fn fade_pixel(pixel: u32, alpha: u8) -> u32 {
    let alpha = u32::from(alpha);
    let channel = |shift: u32| {
        let t = (pixel >> shift & 0xff) * alpha + 127;
        ((t + 1 + (t >> 8)) >> 8) << shift
    };

    channel(0) | channel(8) | channel(16) | channel(24)
}

/// Fade `pixels` in place by `alpha`.
pub fn fade(pixels: &mut [u32], alpha: u8) {
    let done = if pixels.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (blocks, _) = pixels.as_chunks_mut::<8>();
        // SAFETY: AVX2 was detected.
        unsafe { fade_blocks(blocks, alpha) };
        blocks.len() * 8
    } else {
        0
    };

    for pixel in &mut pixels[done..] {
        *pixel = fade_pixel(*pixel, alpha);
    }
}

/// Copy `source` into `target`, an equally long slice, faded by `alpha`.
pub fn fade_copy(target: &mut [u32], source: &[u32], alpha: u8) {
    assert_eq!(target.len(), source.len());

    let done = if target.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (blocks, _) = target.as_chunks_mut::<8>();
        // SAFETY: AVX2 was detected.
        unsafe { fade_copy_blocks(blocks, source.as_chunks::<8>().0, alpha) };
        blocks.len() * 8
    } else {
        0
    };

    for (pixel, &source) in target[done..].iter_mut().zip(&source[done..]) {
        *pixel = fade_pixel(source, alpha);
    }
}

/// # Safety
///
/// The CPU must support AVX2.
#[target_feature(enable = "avx2")]
unsafe fn fade_blocks(blocks: &mut [[u32; 8]], alpha: u8) {
    for block in blocks {
        let ptr: *mut __m256i = block.as_mut_ptr().cast();
        // SAFETY: the block is 32 bytes for the unaligned load and store.
        unsafe { _mm256_storeu_si256(ptr, fade8(_mm256_loadu_si256(ptr), alpha)) };
    }
}

/// # Safety
///
/// The CPU must support AVX2.
#[target_feature(enable = "avx2")]
unsafe fn fade_copy_blocks(blocks: &mut [[u32; 8]], sources: &[[u32; 8]], alpha: u8) {
    for (block, source) in blocks.iter_mut().zip(sources) {
        // SAFETY: both blocks are 32 bytes for the unaligned load and store.
        unsafe {
            let pixels = _mm256_loadu_si256(source.as_ptr().cast());
            _mm256_storeu_si256(block.as_mut_ptr().cast(), fade8(pixels, alpha));
        }
    }
}

/// Eight pixels faded; blue and red in the low bytes of the sixteen-bit lanes, green and
/// alpha shifted down from the high bytes.
#[target_feature(enable = "avx2")]
#[inline]
fn fade8(pixels: __m256i, alpha: u8) -> __m256i {
    let low = _mm256_set1_epi16(0xff);
    let alpha = _mm256_set1_epi16(i16::from(alpha));
    let blue_red = scale(_mm256_and_si256(pixels, low), alpha);
    let green_alpha = scale(_mm256_srli_epi16::<8>(pixels), alpha);

    _mm256_or_si256(blue_red, _mm256_slli_epi16::<8>(green_alpha))
}

/// Sixteen-bit lanes of one channel each, multiplied by `alpha` and rounded.
#[target_feature(enable = "avx2")]
#[inline]
fn scale(lanes: __m256i, alpha: __m256i) -> __m256i {
    let t = _mm256_add_epi16(_mm256_mullo_epi16(lanes, alpha), _mm256_set1_epi16(127));
    let t = _mm256_add_epi16(
        _mm256_add_epi16(t, _mm256_set1_epi16(1)),
        _mm256_srli_epi16::<8>(t),
    );
    _mm256_srli_epi16::<8>(t)
}

#[cfg(test)]
mod tests;
