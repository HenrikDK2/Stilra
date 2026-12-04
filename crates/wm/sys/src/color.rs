//! Optional eight-pixel kernels for wm-color row converters.
use core::arch::x86_64::*;

const BASE: i32 = (127 - 32) << 10;
type Matrix = [[f32; 3]; 3];

pub fn sdr(
    src: &[u32],
    dst: &mut [u32],
    decode: &[f32; 256],
    matrix: &Matrix,
    codes: &[i32],
) -> usize {
    if !std::is_x86_feature_detected!("avx2") || codes.is_empty() {
        return 0;
    }
    assert_eq!(src.len(), dst.len());
    // SAFETY: runtime detection establishes AVX2 support.
    unsafe { sdr_avx(src, dst, decode, matrix, codes) }
}

#[target_feature(enable = "avx2")]
fn sdr_avx(
    src: &[u32],
    dst: &mut [u32],
    decode: &[f32; 256],
    matrix: &Matrix,
    codes: &[i32],
) -> usize {
    let mask = _mm256_set1_epi32(255);
    let last = _mm256_set1_epi32(i32::try_from(codes.len() - 1).unwrap());
    for (p, out) in src
        .as_chunks::<8>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<8>().0)
    {
        // SAFETY: chunk accesses cover eight words. Decode indices are masked
        // to eight bits and code indices clamped to the supplied slice.
        unsafe {
            let p = _mm256_loadu_si256(p.as_ptr().cast());
            let [r, g, b] = [_mm256_srli_epi32::<16>(p), _mm256_srli_epi32::<8>(p), p]
                .map(|c| _mm256_i32gather_ps::<4>(decode.as_ptr(), _mm256_and_si256(c, mask)));
            let [r, g, b] = matrix.map(|[x, y, z]| {
                let v = _mm256_add_ps(
                    _mm256_add_ps(
                        _mm256_mul_ps(r, _mm256_set1_ps(x)),
                        _mm256_mul_ps(g, _mm256_set1_ps(y)),
                    ),
                    _mm256_mul_ps(b, _mm256_set1_ps(z)),
                );
                let bin = _mm256_sub_epi32(
                    _mm256_srli_epi32::<13>(_mm256_castps_si256(v)),
                    _mm256_set1_epi32(BASE),
                );
                _mm256_i32gather_epi32::<4>(
                    codes.as_ptr(),
                    _mm256_min_epi32(last, _mm256_max_epi32(bin, _mm256_setzero_si256())),
                )
            });
            let packed = _mm256_or_si256(
                _mm256_slli_epi32::<20>(r),
                _mm256_or_si256(_mm256_slli_epi32::<10>(g), b),
            );
            _mm256_storeu_si256(out.as_mut_ptr().cast(), packed);
        }
    }
    src.len() / 8 * 8
}
