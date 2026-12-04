/// Blend premultiplied ARGB pixels, preserving the destination's fourth byte.
pub fn blend_argb(dst: &mut [[u8; 4]], src: &[[u8; 4]], background: Option<[u8; 4]>) {
    assert_eq!(src.len(), dst.len());
    let mut processed = 0;

    if src.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (source, _) = src.as_chunks::<8>();
        let (target, _) = dst.as_chunks_mut::<8>();

        // SAFETY: runtime detection establishes AVX2 support.
        unsafe { blend_eight(target, source, background) };
        processed = source.len() * 8;
    }

    for (d, p) in dst[processed..].iter_mut().zip(&src[processed..]) {
        let under = background.unwrap_or(*d);
        let a = 255 - u16::from(p[3]);

        for i in 0..3 {
            d[i] = p[i].saturating_add((u16::from(under[i]) * a / 255) as u8);
        }

        d[3] = under[3];
    }
}

#[target_feature(enable = "avx2")]
fn blend_eight(dst: &mut [[[u8; 4]; 8]], src: &[[[u8; 4]; 8]], background: Option<[u8; 4]>) {
    use core::arch::x86_64::*;
    let zero = _mm256_setzero_si256();
    let ones = _mm256_set1_epi16(1);
    let alpha = _mm256_set1_epi32(0xff00_0000u32 as i32);
    let repeat_alpha = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15,
    ));
    let background = background.map(|p| _mm256_set1_epi32(i32::from_ne_bytes(p)));
    // Exact floor(product / 255) for products up to 255 * 255.
    let scale = |d, inverse| {
        let product = _mm256_mullo_epi16(d, inverse);
        _mm256_srli_epi16::<8>(_mm256_add_epi16(
            _mm256_add_epi16(product, ones),
            _mm256_srli_epi16::<8>(product),
        ))
    };

    for (target, source) in dst.iter_mut().zip(src) {
        // SAFETY: each array covers exactly 32 bytes. Unaligned loads and stores
        // accept any array address, and target is exclusively borrowed.
        unsafe {
            let p = _mm256_loadu_si256(source.as_ptr().cast());
            let under = background.unwrap_or_else(|| _mm256_loadu_si256(target.as_ptr().cast()));
            let inverse =
                _mm256_xor_si256(_mm256_shuffle_epi8(p, repeat_alpha), _mm256_set1_epi8(-1));
            let lo = scale(
                _mm256_unpacklo_epi8(under, zero),
                _mm256_unpacklo_epi8(inverse, zero),
            );
            let hi = scale(
                _mm256_unpackhi_epi8(under, zero),
                _mm256_unpackhi_epi8(inverse, zero),
            );
            let blended = _mm256_adds_epu8(p, _mm256_packus_epi16(lo, hi));
            _mm256_storeu_si256(
                target.as_mut_ptr().cast(),
                _mm256_blendv_epi8(blended, under, alpha),
            );
        }
    }
}
