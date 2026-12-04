//! PQ tone mapping with shared primaries and optional premultiplied coverage.
use core::arch::x86_64::*;

/// View a word-aligned, little-endian compositor image row.
pub fn words(bytes: &[u8]) -> &[u32] {
    // SAFETY: all u32 bit patterns are valid. The returned borrow retains the
    // input lifetime, and align_to checks alignment and partitions the slice.
    let (prefix, words, suffix) = unsafe { bytes.align_to::<u32>() };
    assert!(prefix.is_empty() && suffix.is_empty());
    words
}

/// View a mutable word-aligned compositor image row.
pub fn words_mut(bytes: &mut [u8]) -> &mut [u32] {
    // SAFETY: u32 has no invalid bit patterns. The exclusive borrow and
    // alignment partition come from the original mutable slice.
    let (prefix, words, suffix) = unsafe { bytes.align_to_mut::<u32>() };
    assert!(prefix.is_empty() && suffix.is_empty());
    words
}

pub type Tables<'a> = (&'a [f32], &'a [f32], &'a [f32], &'a [f32]);

pub fn hdr(
    src: &[u32],
    dst: &mut [u32],
    tables: Tables<'_>,
    y: [f32; 3],
    peak: f32,
    back: Option<[f32; 3]>,
) -> usize {
    dispatch(src, dst, tables, y, peak, Backdrop::Constant(back))
}

#[derive(Clone, Copy)]
enum Backdrop<'a> {
    Constant(Option<[f32; 3]>),
    Row {
        decode: &'a [f32],
        pixels: Option<&'a [u32]>,
    },
}

#[expect(
    clippy::too_many_arguments,
    reason = "quality backlog: group related parameters"
)]
pub fn hdr_over(
    src: &[u32],
    dst: &mut [u32],
    tables: Tables<'_>,
    y: [f32; 3],
    peak: f32,
    decode: &[f32],
    pixels: Option<&[u32]>,
) -> usize {
    assert_eq!(decode.len(), 1024);
    if let Some(row) = pixels {
        assert_eq!(row.len(), dst.len());
    }
    dispatch(src, dst, tables, y, peak, Backdrop::Row { decode, pixels })
}

fn dispatch(
    src: &[u32],
    dst: &mut [u32],
    tables: Tables<'_>,
    y: [f32; 3],
    peak: f32,
    back: Backdrop<'_>,
) -> usize {
    if !std::is_x86_feature_detected!("avx2") {
        return 0;
    }
    assert_eq!(src.len(), dst.len());
    let ten = tables.0.len() == 1024;
    assert!(ten || tables.0.len() == 256);
    assert_eq!(tables.1.len(), if ten { 4096 } else { 65536 });
    assert!(tables.2.is_empty() || tables.2.len() >= 2);
    assert!(tables.3.len() >= 2);
    // SAFETY: detection establishes AVX2 support.
    unsafe {
        if ten {
            hdr_avx::<10>(src, dst, tables, y, peak, back)
        } else {
            hdr_avx::<8>(src, dst, tables, y, peak, back)
        }
    }
}

#[target_feature(enable = "avx2")]
fn lookup(table: &[f32], x: __m256) -> __m256 {
    let base = (127 - 32) << 10;
    let bits = _mm256_castps_si256(_mm256_max_ps(x, _mm256_setzero_ps()));
    let bin = _mm256_sub_epi32(_mm256_srli_epi32::<13>(bits), _mm256_set1_epi32(base));
    let idx = _mm256_max_epi32(
        _mm256_setzero_si256(),
        _mm256_min_epi32(
            bin,
            _mm256_set1_epi32(i32::try_from(table.len() - 2).unwrap()),
        ),
    );
    let frac = _mm256_mul_ps(
        _mm256_cvtepi32_ps(_mm256_and_si256(bits, _mm256_set1_epi32(8191))),
        _mm256_set1_ps(1. / 8192.),
    );
    // SAFETY: idx is clamped to 0..=len-2, so both adjacent samples exist.
    unsafe {
        let a = _mm256_i32gather_ps::<4>(table.as_ptr(), idx);
        let b = _mm256_i32gather_ps::<4>(table.as_ptr().add(1), idx);
        _mm256_blendv_ps(
            _mm256_add_ps(a, _mm256_mul_ps(frac, _mm256_sub_ps(b, a))),
            _mm256_mul_ps(
                _mm256_castsi256_ps(bits),
                _mm256_set1_ps(table[0] * 4294967296.),
            ),
            _mm256_castsi256_ps(_mm256_cmpgt_epi32(_mm256_setzero_si256(), bin)),
        )
    }
}

// A PQ10 code changes by less than one across a ten-mantissa-bit bin.
#[target_feature(enable = "avx2")]
fn encode_code(table: &[f32], v: __m256) -> __m256i {
    let bits = _mm256_castps_si256(_mm256_max_ps(_mm256_setzero_ps(), v));
    let bin = _mm256_sub_epi32(
        _mm256_srli_epi32::<13>(bits),
        _mm256_set1_epi32((127 - 32) << 10),
    );
    let idx = _mm256_max_epi32(
        _mm256_setzero_si256(),
        _mm256_min_epi32(
            bin,
            _mm256_set1_epi32(i32::try_from(table.len() - 1).unwrap()),
        ),
    );
    // SAFETY: index clamped to the nonempty encode table.
    let encoded = unsafe { _mm256_i32gather_ps::<4>(table.as_ptr(), idx) };
    _mm256_cvttps_epi32(_mm256_add_ps(
        _mm256_mul_ps(encoded, _mm256_set1_ps(1023.)),
        _mm256_set1_ps(0.5),
    ))
}

#[target_feature(enable = "avx2")]
#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn hdr_avx<const BITS: i32>(
    src: &[u32],
    dst: &mut [u32],
    tables: Tables<'_>,
    weights: [f32; 3],
    peak: f32,
    back: Backdrop<'_>,
) -> usize {
    let (decode, straight, tone, encode) = tables;
    let zero = _mm256_setzero_ps();
    let one = _mm256_set1_ps(1.);
    let peak = _mm256_set1_ps(peak);
    for (block, (p, d)) in src
        .as_chunks::<8>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<8>().0)
        .enumerate()
    {
        // SAFETY: chunk accesses cover eight words. Table lengths match the channel and alpha bit widths.
        unsafe {
            let p = _mm256_loadu_si256(p.as_ptr().cast());
            let alpha = if BITS == 10 {
                _mm256_srli_epi32::<30>(p)
            } else {
                _mm256_srli_epi32::<24>(p)
            };
            let rgb = [
                _mm256_srli_epi32::<BITS>(_mm256_srli_epi32::<BITS>(p)),
                _mm256_srli_epi32::<BITS>(p),
                p,
            ]
            .map(|v| {
                let c = _mm256_and_si256(v, _mm256_set1_epi32((1 << BITS) - 1));
                if !matches!(back, Backdrop::Constant(None)) {
                    _mm256_i32gather_ps::<4>(
                        straight.as_ptr(),
                        _mm256_or_si256(c, _mm256_slli_epi32::<BITS>(alpha)),
                    )
                } else {
                    _mm256_i32gather_ps::<4>(decode.as_ptr(), c)
                }
            });
            let rgb = if tone.is_empty() {
                rgb
            } else {
                let [r, g, b] =
                    std::array::from_fn(|i| _mm256_mul_ps(rgb[i], _mm256_set1_ps(weights[i])));
                let y = _mm256_add_ps(_mm256_add_ps(r, g), b);
                let mapped = lookup(tone, y);
                let rgb = rgb.map(|c| {
                    _mm256_div_ps(
                        _mm256_mul_ps(c, mapped),
                        _mm256_max_ps(y, _mm256_set1_ps(f32::MIN_POSITIVE)),
                    )
                });
                let rgb =
                    rgb.map(|v| _mm256_blendv_ps(v, mapped, _mm256_cmp_ps::<_CMP_EQ_OQ>(y, zero)));
                let max = _mm256_max_ps(rgb[0], _mm256_max_ps(rgb[1], rgb[2]));
                let neutral = _mm256_min_ps(mapped, peak);
                let scale = _mm256_div_ps(_mm256_sub_ps(peak, neutral), _mm256_sub_ps(max, mapped));
                std::array::from_fn(|i| {
                    let c = rgb[i];
                    let compressed = _mm256_min_ps(
                        peak,
                        _mm256_max_ps(
                            zero,
                            _mm256_add_ps(
                                neutral,
                                _mm256_mul_ps(_mm256_min_ps(scale, one), _mm256_sub_ps(c, mapped)),
                            ),
                        ),
                    );
                    _mm256_blendv_ps(c, compressed, _mm256_cmp_ps::<_CMP_GT_OQ>(max, peak))
                })
            };
            let a = _mm256_div_ps(
                _mm256_cvtepi32_ps(alpha),
                _mm256_set1_ps(if BITS == 10 { 3. } else { 255. }),
            );
            let background = match back {
                Backdrop::Constant(value) => value.map(|rgb| rgb.map(|c| _mm256_set1_ps(c))),
                Backdrop::Row { decode, pixels } => {
                    let ptr = pixels.map_or_else(|| d.as_ptr(), |row| row[block * 8..].as_ptr());
                    // SAFETY: the source row has dst.len() words and each masked index fits decode.
                    let word = _mm256_loadu_si256(ptr.cast());
                    Some(
                        [
                            _mm256_srli_epi32::<20>(word),
                            _mm256_srli_epi32::<10>(word),
                            word,
                        ]
                        .map(|v| {
                            _mm256_i32gather_ps::<4>(
                                decode.as_ptr(),
                                _mm256_and_si256(v, _mm256_set1_epi32(1023)),
                            )
                        }),
                    )
                }
            };
            let [r, g, b] = std::array::from_fn(|i| {
                let mut v = rgb[i];
                if let Some(bg) = background {
                    v = _mm256_add_ps(
                        _mm256_mul_ps(a, v),
                        _mm256_mul_ps(_mm256_sub_ps(one, a), bg[i]),
                    );
                }
                encode_code(encode, v)
            });
            _mm256_storeu_si256(
                d.as_mut_ptr().cast(),
                _mm256_or_si256(
                    _mm256_slli_epi32::<20>(r),
                    _mm256_or_si256(_mm256_slli_epi32::<10>(g), b),
                ),
            );
        }
    }
    src.len() / 8 * 8
}
