//! Premultiplied surface over a cached backdrop, with one final store.
type Pixel = [u8; 4];

#[derive(Clone, Copy)]
pub enum Backdrop<'a> {
    Frame,
    Solid(Pixel),
    Rows(&'a [Pixel], &'a [Pixel], u8),
}

pub fn blend(dst: &mut [Pixel], src: &[Pixel], backdrop: Backdrop<'_>, opacity: u8, alpha: bool) {
    assert_eq!(dst.len(), src.len());
    if let Backdrop::Rows(first, next, _) = backdrop {
        assert_eq!(dst.len(), first.len());
        assert_eq!(dst.len(), next.len());
    }
    let strength = (u16::from(opacity) * 256 + 50) / 100;
    let mut done = 0;
    if src.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (target, _) = dst.as_chunks_mut::<8>();
        // SAFETY: detection establishes AVX2 support.
        unsafe {
            eight(target, src.as_chunks::<8>().0, backdrop, strength, alpha);
        }
        done = target.len() * 8;
    }
    for (i, (d, p)) in dst[done..].iter_mut().zip(&src[done..]).enumerate() {
        let (b, next, weight) = match backdrop {
            Backdrop::Frame => (*d, *d, 0),
            Backdrop::Solid(color) => (color, color, 0),
            Backdrop::Rows(first, next, w) => (first[done + i], next[done + i], w),
        };
        let inverse = if alpha {
            256 - (u32::from(p[3]) * u32::from(strength) / 255) as u16
        } else {
            256 - strength
        };
        for c in 0..3 {
            let under = (u32::from(b[c]) * (256 - u32::from(weight))
                + u32::from(next[c]) * u32::from(weight)
                + 128)
                >> 8;
            d[c] = ((u32::from(p[c]) * u32::from(strength) + under * u32::from(inverse) + 128) >> 8)
                .min(255) as u8;
        }
        d[3] = 255;
    }
}

#[target_feature(enable = "avx2")]
fn eight(
    dst: &mut [[Pixel; 8]],
    src: &[[Pixel; 8]],
    backdrop: Backdrop<'_>,
    strength: u16,
    alpha: bool,
) {
    use core::arch::x86_64::*;
    let zero = _mm256_setzero_si256();
    let factor = _mm256_set1_epi16(strength as i16);
    let inverse = _mm256_set1_epi16((256 - strength) as i16);
    let spread = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15,
    ));
    for (i, (d, p)) in dst.iter_mut().zip(src).enumerate() {
        // SAFETY: arrays provide 32 readable or exclusively writable bytes.
        unsafe {
            let p = _mm256_loadu_si256(p.as_ptr().cast());
            let b = match backdrop {
                Backdrop::Frame => _mm256_loadu_si256(d.as_ptr().cast()),
                Backdrop::Solid(color) => _mm256_set1_epi32(i32::from_ne_bytes(color)),
                Backdrop::Rows(first, next, weight) => {
                    let b = _mm256_loadu_si256(first.as_chunks::<8>().0[i].as_ptr().cast());
                    if weight == 0 {
                        b
                    } else {
                        let yfactor = _mm256_set1_epi16(i16::from(weight));
                        let other = _mm256_loadu_si256(next.as_chunks::<8>().0[i].as_ptr().cast());
                        // Unsigned weighted sums fit in 16 bits including rounding.
                        let lerp_unsigned = |a, c| {
                            _mm256_srli_epi16::<8>(_mm256_add_epi16(
                                _mm256_add_epi16(
                                    _mm256_mullo_epi16(
                                        a,
                                        _mm256_set1_epi16(256 - i16::from(weight)),
                                    ),
                                    _mm256_mullo_epi16(c, yfactor),
                                ),
                                _mm256_set1_epi16(128),
                            ))
                        };
                        _mm256_packus_epi16(
                            lerp_unsigned(
                                _mm256_unpacklo_epi8(b, zero),
                                _mm256_unpacklo_epi8(other, zero),
                            ),
                            lerp_unsigned(
                                _mm256_unpackhi_epi8(b, zero),
                                _mm256_unpackhi_epi8(other, zero),
                            ),
                        )
                    }
                }
            };
            let alphas = _mm256_shuffle_epi8(p, spread);
            let mix = |p, b, a| {
                let inv = if alpha {
                    // Exact floor(alpha * strength / 255).
                    let prod = _mm256_mullo_epi16(a, factor);
                    let scaled = _mm256_add_epi16(
                        _mm256_srli_epi16::<8>(prod),
                        _mm256_srli_epi16::<8>(_mm256_add_epi16(
                            _mm256_and_si256(prod, _mm256_set1_epi16(255)),
                            _mm256_add_epi16(_mm256_srli_epi16::<8>(prod), _mm256_set1_epi16(1)),
                        )),
                    );
                    _mm256_sub_epi16(_mm256_set1_epi16(256), scaled)
                } else {
                    inverse
                };
                _mm256_srli_epi16::<8>(_mm256_adds_epu16(
                    _mm256_adds_epu16(_mm256_mullo_epi16(p, factor), _mm256_mullo_epi16(b, inv)),
                    _mm256_set1_epi16(128),
                ))
            };
            let lo = mix(
                _mm256_unpacklo_epi8(p, zero),
                _mm256_unpacklo_epi8(b, zero),
                _mm256_unpacklo_epi8(alphas, zero),
            );
            let hi = mix(
                _mm256_unpackhi_epi8(p, zero),
                _mm256_unpackhi_epi8(b, zero),
                _mm256_unpackhi_epi8(alphas, zero),
            );
            let out = _mm256_or_si256(_mm256_packus_epi16(lo, hi), _mm256_set1_epi32(-16777216));
            _mm256_storeu_si256(d.as_mut_ptr().cast(), out);
        }
    }
}
