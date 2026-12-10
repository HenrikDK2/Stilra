//! Premultiplied ARGB "over" blend that keeps the destination's fourth byte.

use core::arch::x86_64::*;

/// One premultiplied pixel in memory order: blue, green, red, alpha.
type Pixel = [u8; 4];

/// Index of the alpha byte inside a [`Pixel`].
const ALPHA: usize = 3;

/// Byte mask selecting the alpha byte of each pixel in a vector.
const ALPHA_BYTES: u32 = 0xff00_0000;

/// Blend premultiplied ARGB pixels, preserving the destination's fourth byte.
pub fn blend_argb(dst: &mut [Pixel], src: &[Pixel], background: Option<Pixel>) {
    assert_eq!(src.len(), dst.len());

    let mut processed = 0;

    if src.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (source, _) = src.as_chunks::<8>();
        let (target, _) = dst.as_chunks_mut::<8>();

        // SAFETY: runtime detection establishes AVX2 support.
        unsafe { blend_avx2(target, source, background) };
        processed = source.len() * 8;
    }

    // Scalar tail for the last pixels that do not fill a group of eight.
    for (target, source) in dst[processed..].iter_mut().zip(&src[processed..]) {
        let under = background.unwrap_or(*target);
        let transparency = 255 - u16::from(source[ALPHA]);

        for channel in 0..3 {
            let covered = (u16::from(under[channel]) * transparency / 255) as u8;
            target[channel] = source[channel].saturating_add(covered);
        }

        target[ALPHA] = under[ALPHA];
    }
}

/// Blend eight pixels per iteration; same arithmetic as the scalar tail.
#[target_feature(enable = "avx2")]
fn blend_avx2(dst: &mut [[Pixel; 8]], src: &[[Pixel; 8]], background: Option<Pixel>) {
    let zero = _mm256_setzero_si256();
    let alpha_bytes = _mm256_set1_epi32(ALPHA_BYTES as i32);
    let spread = alpha_spread_mask();
    let background = background.map(|pixel| _mm256_set1_epi32(i32::from_ne_bytes(pixel)));

    for (target, source) in dst.iter_mut().zip(src) {
        // SAFETY: each array covers exactly 32 bytes. Unaligned loads and stores
        // accept any array address, and target is exclusively borrowed.
        // The helper only needs AVX2, which this function enables.
        unsafe {
            let surface = _mm256_loadu_si256(source.as_ptr().cast());
            let under = background.unwrap_or_else(|| _mm256_loadu_si256(target.as_ptr().cast()));
            let transparency =
                _mm256_xor_si256(_mm256_shuffle_epi8(surface, spread), _mm256_set1_epi8(-1));

            let lo = scale_by_255ths(
                _mm256_unpacklo_epi8(under, zero),
                _mm256_unpacklo_epi8(transparency, zero),
            );
            let hi = scale_by_255ths(
                _mm256_unpackhi_epi8(under, zero),
                _mm256_unpackhi_epi8(transparency, zero),
            );
            let blended = _mm256_adds_epu8(surface, _mm256_packus_epi16(lo, hi));

            // Keep the background's alpha byte, take the blend elsewhere.
            _mm256_storeu_si256(
                target.as_mut_ptr().cast(),
                _mm256_blendv_epi8(blended, under, alpha_bytes),
            );
        }
    }
}

/// Exact `floor(channel * factor / 255)` for 16-bit lanes with products up to 255 * 255.
///
/// # Safety
///
/// The CPU must support AVX2.
#[inline(always)]
unsafe fn scale_by_255ths(channel: __m256i, factor: __m256i) -> __m256i {
    // SAFETY: the caller guarantees AVX2.
    unsafe {
        let product = _mm256_mullo_epi16(channel, factor);
        _mm256_srli_epi16::<8>(_mm256_add_epi16(
            _mm256_add_epi16(product, _mm256_set1_epi16(1)),
            _mm256_srli_epi16::<8>(product),
        ))
    }
}

/// Shuffle mask that copies each pixel's alpha byte into all four of its bytes.
#[target_feature(enable = "avx2")]
fn alpha_spread_mask() -> __m256i {
    _mm256_broadcastsi128_si256(_mm_setr_epi8(
        3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15,
    ))
}
