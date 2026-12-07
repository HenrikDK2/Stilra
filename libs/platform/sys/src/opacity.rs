//! Premultiplied surface over a cached backdrop, with one final store.

use core::arch::x86_64::*;

/// One premultiplied pixel in memory order: blue, green, red, alpha.
type Pixel = [u8; 4];

/// Index of the alpha byte inside a [`Pixel`].
const ALPHA: usize = 3;

/// Fixed-point weights are fractions of 256.
const FULL_WEIGHT: u16 = 256;

/// Alpha byte of every blended pixel: the output is always opaque.
const OPAQUE_ALPHA: u32 = 0xff00_0000;

/// What lies under the blended surface.
#[derive(Clone, Copy)]
pub enum Backdrop<'a> {
    /// The pixels already stored in the destination.
    Frame,
    /// One solid color.
    Solid(Pixel),
    /// Two cached rows, mixed with a weight out of 256 toward the second row.
    Rows(&'a [Pixel], &'a [Pixel], u8),
}

/// A reusable column map for scaling an opaque image over the frame.
///
/// ```
/// use stilra_sys::opacity::SampledRow;
/// let mut samples = SampledRow::default();
/// samples.prepare(2, [0, 0, 1]);
/// samples.blend(&mut [[0; 4]; 3], &[[255; 4]; 2], 50);
/// ```
#[derive(Default)]
pub struct SampledRow {
    columns: Vec<i32>,
    contiguous: Vec<bool>,
    source_width: usize,
}

impl SampledRow {
    /// Validate the column map once, then reuse it for rows of `source_width` pixels.
    pub fn prepare(&mut self, source_width: usize, columns: impl IntoIterator<Item = usize>) {
        self.source_width = source_width;
        self.contiguous.clear();
        self.columns.clear();
        self.columns.extend(columns.into_iter().map(|column| {
            assert!(column < source_width);
            i32::try_from(column).expect("source column fits a signed vector index")
        }));
        self.contiguous.extend(
            self.columns
                .as_chunks::<8>()
                .0
                .iter()
                .map(|group| group.windows(2).all(|pair| pair[1] - pair[0] == 1)),
        );
    }

    /// Draw one sampled opaque source row at `opacity` percent.
    pub fn blend(&self, dst: &mut [Pixel], src: &[Pixel], opacity: u8) {
        assert_eq!(dst.len(), self.columns.len());
        assert!(src.len() >= self.source_width);
        assert_eq!(self.contiguous.len(), dst.len() / 8);

        let strength = opacity_strength(opacity);
        let inverse = FULL_WEIGHT - strength;
        let mut done = 0;

        if dst.len() >= 8 && std::is_x86_feature_detected!("avx2") {
            let (groups, _) = dst.as_chunks_mut::<8>();

            // SAFETY: detection establishes AVX2. prepare checked each column and
            // the source covers them. The destination length matches the map.
            unsafe { self.blend_avx2(groups, src, strength, inverse) };
            done = groups.len() * 8;
        }

        for (target, &column) in dst[done..].iter_mut().zip(&self.columns[done..]) {
            let source = src[column as usize];

            for channel in 0..3 {
                target[channel] =
                    mix_channel(source[channel], target[channel].into(), strength, inverse);
            }

            target[ALPHA] = 255;
        }
    }

    #[target_feature(enable = "avx2")]
    fn blend_avx2(&self, dst: &mut [[Pixel; 8]], src: &[Pixel], strength: u16, inverse: u16) {
        let zero = _mm256_setzero_si256();
        let factor = _mm256_set1_epi16(strength as i16);
        let inverse = _mm256_set1_epi16(inverse as i16);
        let opaque = _mm256_set1_epi32(OPAQUE_ALPHA as i32);
        let groups = self.columns.as_chunks::<8>().0;

        for ((target, columns), &contiguous) in dst.iter_mut().zip(groups).zip(&self.contiguous) {
            // SAFETY: prepare checked every column against the source width, and
            // marks contiguous groups only when all eight adjacent pixels exist.
            // These arrays provide 32 readable or exclusively writable bytes.
            unsafe {
                let source = if contiguous {
                    _mm256_loadu_si256(src.as_ptr().add(columns[0] as usize).cast())
                } else {
                    let indices = _mm256_loadu_si256(columns.as_ptr().cast());
                    _mm256_i32gather_epi32::<4>(src.as_ptr().cast(), indices)
                };
                let under = _mm256_loadu_si256(target.as_ptr().cast());
                let lo = mix_lanes(
                    _mm256_unpacklo_epi8(source, zero),
                    _mm256_unpacklo_epi8(under, zero),
                    factor,
                    inverse,
                );
                let hi = mix_lanes(
                    _mm256_unpackhi_epi8(source, zero),
                    _mm256_unpackhi_epi8(under, zero),
                    factor,
                    inverse,
                );
                let out = _mm256_or_si256(_mm256_packus_epi16(lo, hi), opaque);
                _mm256_storeu_si256(target.as_mut_ptr().cast(), out);
            }
        }
    }
}

/// Draw `src` at `opacity` percent over `backdrop` into `dst`.
///
/// With `alpha` set, each surface pixel also lets the backdrop through by its
/// own alpha; otherwise the surface is treated as opaque.
pub fn blend(dst: &mut [Pixel], src: &[Pixel], backdrop: Backdrop<'_>, opacity: u8, alpha: bool) {
    assert_eq!(dst.len(), src.len());

    if let Backdrop::Rows(first, next, _) = backdrop {
        assert_eq!(dst.len(), first.len());
        assert_eq!(dst.len(), next.len());
    }

    let strength = opacity_strength(opacity);
    let mut done = 0;

    if src.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (target, _) = dst.as_chunks_mut::<8>();

        // SAFETY: detection establishes AVX2 support.
        unsafe {
            blend_avx2(target, src.as_chunks::<8>().0, backdrop, strength, alpha);
        }

        done = target.len() * 8;
    }

    // Scalar tail for the last pixels that do not fill a group of eight.
    for (index, (target, source)) in dst[done..].iter_mut().zip(&src[done..]).enumerate() {
        let (first, next, weight) = match backdrop {
            Backdrop::Frame => (*target, *target, 0),
            Backdrop::Solid(color) => (color, color, 0),
            Backdrop::Rows(first, next, weight) => {
                (first[done + index], next[done + index], weight)
            }
        };

        let inverse = if alpha {
            FULL_WEIGHT - (u32::from(source[ALPHA]) * u32::from(strength) / 255) as u16
        } else {
            FULL_WEIGHT - strength
        };

        for channel in 0..3 {
            let under = lerp_channel(first[channel], next[channel], weight);
            target[channel] = mix_channel(source[channel], under, strength, inverse);
        }

        target[ALPHA] = 255;
    }
}

/// Convert an opacity percentage to a rounded weight out of 256.
fn opacity_strength(opacity: u8) -> u16 {
    (u16::from(opacity) * FULL_WEIGHT + 50) / 100
}

/// Mix two backdrop channels with `weight` out of 256 toward `next`, rounded.
#[inline(always)]
fn lerp_channel(first: u8, next: u8, weight: u8) -> u32 {
    let first_weight = u32::from(FULL_WEIGHT) - u32::from(weight);
    (u32::from(first) * first_weight + u32::from(next) * u32::from(weight) + 128) >> 8
}

/// Surface channel at `strength` plus backdrop channel at `inverse`, rounded and clamped.
#[inline(always)]
fn mix_channel(surface: u8, under: u32, strength: u16, inverse: u16) -> u8 {
    let sum = u32::from(surface) * u32::from(strength) + under * u32::from(inverse) + 128;
    (sum >> 8).min(255) as u8
}

/// Blend eight pixels per iteration; same arithmetic as the scalar tail.
#[target_feature(enable = "avx2")]
fn blend_avx2(
    dst: &mut [[Pixel; 8]],
    src: &[[Pixel; 8]],
    backdrop: Backdrop<'_>,
    strength: u16,
    alpha: bool,
) {
    let zero = _mm256_setzero_si256();
    let factor = _mm256_set1_epi16(strength as i16);
    let inverse = _mm256_set1_epi16((FULL_WEIGHT - strength) as i16);
    let spread = alpha_spread_mask();

    for (chunk, (target, source)) in dst.iter_mut().zip(src).enumerate() {
        // SAFETY: arrays provide 32 readable or exclusively writable bytes.
        // The helpers only need AVX2, which this function enables.
        unsafe {
            let surface = _mm256_loadu_si256(source.as_ptr().cast());
            let under = load_backdrop(backdrop, target, chunk);
            let alphas = _mm256_shuffle_epi8(surface, spread);

            let lo_inverse =
                backdrop_weight(_mm256_unpacklo_epi8(alphas, zero), factor, inverse, alpha);
            let lo = mix_lanes(
                _mm256_unpacklo_epi8(surface, zero),
                _mm256_unpacklo_epi8(under, zero),
                factor,
                lo_inverse,
            );
            let hi_inverse =
                backdrop_weight(_mm256_unpackhi_epi8(alphas, zero), factor, inverse, alpha);
            let hi = mix_lanes(
                _mm256_unpackhi_epi8(surface, zero),
                _mm256_unpackhi_epi8(under, zero),
                factor,
                hi_inverse,
            );

            let opaque = _mm256_set1_epi32(OPAQUE_ALPHA as i32);
            let out = _mm256_or_si256(_mm256_packus_epi16(lo, hi), opaque);
            _mm256_storeu_si256(target.as_mut_ptr().cast(), out);
        }
    }
}

/// Shuffle mask that copies each pixel's alpha byte into all four of its bytes.
#[target_feature(enable = "avx2")]
pub(crate) fn alpha_spread_mask() -> __m256i {
    _mm256_broadcastsi128_si256(_mm_setr_epi8(
        3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15,
    ))
}

/// Load the eight backdrop pixels under `target`, which is chunk `chunk` of the row.
///
/// # Safety
///
/// The CPU must support AVX2.
#[inline(always)]
unsafe fn load_backdrop(backdrop: Backdrop<'_>, target: &[Pixel; 8], chunk: usize) -> __m256i {
    // SAFETY: each array provides 32 readable bytes; the caller guarantees AVX2.
    unsafe {
        match backdrop {
            Backdrop::Frame => _mm256_loadu_si256(target.as_ptr().cast()),
            Backdrop::Solid(color) => _mm256_set1_epi32(i32::from_ne_bytes(color)),
            Backdrop::Rows(first, next, weight) => {
                let first = _mm256_loadu_si256(first.as_chunks::<8>().0[chunk].as_ptr().cast());

                if weight == 0 {
                    first
                } else {
                    let next = _mm256_loadu_si256(next.as_chunks::<8>().0[chunk].as_ptr().cast());
                    lerp_rows(first, next, weight)
                }
            }
        }
    }
}

/// Mix two rows of eight pixels with `weight` out of 256 toward `next`, rounded.
///
/// # Safety
///
/// The CPU must support AVX2.
#[inline(always)]
unsafe fn lerp_rows(first: __m256i, next: __m256i, weight: u8) -> __m256i {
    // SAFETY: the caller guarantees AVX2.
    unsafe {
        let zero = _mm256_setzero_si256();
        let weight = _mm256_set1_epi16(i16::from(weight) * 128);
        _mm256_packus_epi16(
            lerp_lanes(
                _mm256_unpacklo_epi8(first, zero),
                _mm256_unpacklo_epi8(next, zero),
                weight,
            ),
            lerp_lanes(
                _mm256_unpackhi_epi8(first, zero),
                _mm256_unpackhi_epi8(next, zero),
                weight,
            ),
        )
    }
}

/// Add the rounded signed difference at a weight out of 32768.
///
/// # Safety
///
/// The CPU must support AVX2.
#[inline(always)]
unsafe fn lerp_lanes(first: __m256i, next: __m256i, weight: __m256i) -> __m256i {
    // SAFETY: the caller guarantees AVX2.
    unsafe {
        let difference = _mm256_sub_epi16(next, first);
        _mm256_add_epi16(first, _mm256_mulhrs_epi16(difference, weight))
    }
}

/// Backdrop weight per 16-bit lane: `256 - floor(alpha * strength / 255)` with
/// per-pixel alpha, else the constant `inverse`.
///
/// # Safety
///
/// The CPU must support AVX2.
#[inline(always)]
unsafe fn backdrop_weight(
    alphas: __m256i,
    factor: __m256i,
    inverse: __m256i,
    alpha: bool,
) -> __m256i {
    if !alpha {
        return inverse;
    }

    // SAFETY: the caller guarantees AVX2.
    unsafe {
        // Exact floor(alpha * strength / 255).
        let product = _mm256_mullo_epi16(alphas, factor);
        let scaled = _mm256_add_epi16(
            _mm256_srli_epi16::<8>(product),
            _mm256_srli_epi16::<8>(_mm256_add_epi16(
                _mm256_and_si256(product, _mm256_set1_epi16(255)),
                _mm256_add_epi16(_mm256_srli_epi16::<8>(product), _mm256_set1_epi16(1)),
            )),
        );
        _mm256_sub_epi16(_mm256_set1_epi16(FULL_WEIGHT as i16), scaled)
    }
}

/// Surface lanes at `factor` plus backdrop lanes at `inverse`, rounded with saturation.
///
/// # Safety
///
/// The CPU must support AVX2.
#[inline(always)]
unsafe fn mix_lanes(
    surface: __m256i,
    under: __m256i,
    factor: __m256i,
    inverse: __m256i,
) -> __m256i {
    // SAFETY: the caller guarantees AVX2.
    unsafe {
        _mm256_srli_epi16::<8>(_mm256_adds_epu16(
            _mm256_adds_epu16(
                _mm256_mullo_epi16(surface, factor),
                _mm256_mullo_epi16(under, inverse),
            ),
            _mm256_set1_epi16(128),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Backdrop, SampledRow, blend};

    #[test]
    fn sampled_opaque_rows_match_expanded_rows() {
        let source: Vec<_> = (0..64u8)
            .map(|code| [code * 3, 255 - code, code * 2, code])
            .collect();
        let mut samples = SampledRow::default();

        for columns in [
            (0..27).collect::<Vec<_>>(),
            (0..27).map(|i| i * 2).collect(),
            (0..17).map(|i| i / 2).collect(),
        ] {
            let expanded: Vec<_> = columns.iter().map(|&x| source[x]).collect();
            samples.prepare(source.len(), columns);

            for opacity in 0..=100 {
                let mut actual = vec![[249, 62, 16, 4]; expanded.len()];
                let mut expected = actual.clone();
                blend(&mut expected, &expanded, Backdrop::Frame, opacity, false);
                samples.blend(&mut actual, &source, opacity);
                assert_eq!(actual, expected);
            }
        }
    }
}
