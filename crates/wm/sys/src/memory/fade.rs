/// Interpolate opaque RGB pixels with an eight-bit fractional weight.
pub fn fade(dst: &mut [u32], old: &[u32], new: &[u32], t: u32) {
    assert!(t <= 256 && dst.len() == old.len() && old.len() == new.len());
    let mut processed = 0;
    if std::is_x86_feature_detected!("avx2") {
        let chunks = dst.as_chunks_mut::<8>().0;
        // SAFETY: runtime detection establishes AVX2 support.
        unsafe { fade_eight(chunks, old.as_chunks().0, new.as_chunks().0, t) };
        processed = chunks.len() * 8;
    }
    for ((dst, &a), &b) in dst[processed..]
        .iter_mut()
        .zip(&old[processed..])
        .zip(&new[processed..])
    {
        let rb = ((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8 & 0xff00ff;
        let g = ((a & 0xff00) * (256 - t) + (b & 0xff00) * t) >> 8 & 0xff00;
        *dst = 0xff000000 | rb | g;
    }
}

#[target_feature(enable = "avx2")]
fn fade_eight(dst: &mut [[u32; 8]], old: &[[u32; 8]], new: &[[u32; 8]], t: u32) {
    use core::arch::x86_64::*;
    let t = _mm256_set1_epi16(t as i16);
    let mix = |a, b| {
        let delta = _mm256_mullo_epi16(_mm256_sub_epi16(b, a), t);
        _mm256_add_epi16(_mm256_slli_epi16::<8>(a), delta)
    };
    let mask = _mm256_set1_epi16(255);
    for ((dst, old), new) in dst.iter_mut().zip(old).zip(new) {
        // SAFETY: each array covers exactly 32 bytes. Unaligned loads and stores
        // accept any array address, and dst is exclusively borrowed.
        unsafe {
            let a = _mm256_loadu_si256(old.as_ptr().cast());
            let b = _mm256_loadu_si256(new.as_ptr().cast());
            let rb = mix(_mm256_and_si256(a, mask), _mm256_and_si256(b, mask));
            let ga = mix(_mm256_srli_epi16::<8>(a), _mm256_srli_epi16::<8>(b));
            let out = _mm256_or_si256(_mm256_srli_epi16::<8>(rb), _mm256_andnot_si256(mask, ga));
            _mm256_storeu_si256(dst.as_mut_ptr().cast(), out);
        }
    }
}
