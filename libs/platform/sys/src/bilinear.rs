//! Exact fixed-point SIMD for groups of four horizontally resampled pixels.

use core::arch::x86_64::*;

type Pixel = [u8; 4];

/// Horizontal taps prepared once for repeated rows. Every group of four
/// output pixels must read from four adjacent source pixels.
///
/// ```
/// use stilra_sys::bilinear::HorizontalFilter;
///
/// let source = [[20; 4], [40; 4], [60; 4], [80; 4]];
/// if let Some(filter) = HorizontalFilter::<1>::new(4, [[(0, 1, 128); 4]]) {
///     let mut output = [[[0; 4]; 4]];
///     assert!(filter.filter(&source, &mut output));
///     assert_eq!(output, [[[30; 4]; 4]]);
/// }
/// ```
pub struct HorizontalFilter<const CAPACITY: usize> {
    blocks: [Block; CAPACITY],
    len: usize,
    source_width: usize,
}

#[derive(Clone, Copy, Default)]
struct Block {
    start: usize,
    first_mask: [u8; 16],
    next_mask: [u8; 16],
    weights: [u8; 16],
}

impl Block {
    fn new(source_width: usize, taps: [(usize, usize, u8); 4]) -> Option<Self> {
        let start = taps[0].0.min(source_width - 4);
        let mut first_mask = [0; 16];
        let mut next_mask = [0; 16];
        let mut weights = [0; 16];

        for (index, (first, next, weight)) in taps.into_iter().enumerate() {
            if !(start..start + 4).contains(&first) || !(start..start + 4).contains(&next) {
                return None;
            }

            for channel in 0..4 {
                let lane = index * 4 + channel;
                first_mask[lane] = ((first - start) * 4 + channel) as u8;
                next_mask[lane] = ((next - start) * 4 + channel) as u8;
                weights[lane] = weight;
            }
        }

        Some(Self {
            start,
            first_mask,
            next_mask,
            weights,
        })
    }
}

impl<const CAPACITY: usize> HorizontalFilter<CAPACITY> {
    /// The last item in each tap is the weight out of 256 toward the next pixel.
    /// Returns `None` if any group cannot use the vector path.
    pub fn new(
        source_width: usize,
        groups: impl IntoIterator<Item = [(usize, usize, u8); 4]>,
    ) -> Option<Self> {
        if source_width < 4 || !std::is_x86_feature_detected!("ssse3") {
            return None;
        }

        let mut blocks = [Block::default(); CAPACITY];
        let mut len = 0;

        for taps in groups {
            *blocks.get_mut(len)? = Block::new(source_width, taps)?;
            len += 1;
        }

        Some(Self {
            blocks,
            len,
            source_width,
        })
    }

    /// Returns false and leaves the destination alone if the slices do not fit.
    pub fn filter(&self, source: &[Pixel], target: &mut [[Pixel; 4]]) -> bool {
        if source.len() < self.source_width || target.len() != self.len {
            return false;
        }

        let blocks = &self.blocks[..self.len];

        if std::is_x86_feature_detected!("avx2") && blocks.len() >= 2 {
            let (pairs, tail) = blocks.as_chunks::<2>();
            let (out, out_tail) = target.as_chunks_mut::<2>();

            // SAFETY: AVX2 was detected and construction validated the source
            // span of each group. Each output pair holds 32 writable bytes.
            unsafe {
                filter_avx2(pairs, source, out);
                filter_ssse3(tail, source, out_tail);
            }
        } else {
            // SAFETY: construction verified SSSE3 support. Each block reads
            // four pixels within source_width and each target has four pixels.
            unsafe {
                filter_ssse3(blocks, source, target);
            }
        }

        true
    }
}

/// # Safety
/// The CPU must support SSSE3 and every block must address four source pixels.
#[target_feature(enable = "ssse3")]
unsafe fn filter_ssse3(blocks: &[Block], source: &[Pixel], target: &mut [[Pixel; 4]]) {
    for (block, out) in blocks.iter().zip(target) {
        // SAFETY: every block has 16 bytes within source. Each other load or
        // store uses 16 bytes of its own fixed-size array.
        unsafe {
            let input = _mm_loadu_si128(source.as_ptr().add(block.start).cast());
            let first = _mm_shuffle_epi8(input, _mm_loadu_si128(block.first_mask.as_ptr().cast()));
            let next = _mm_shuffle_epi8(input, _mm_loadu_si128(block.next_mask.as_ptr().cast()));
            let zero = _mm_setzero_si128();
            let low = _mm_sub_epi16(
                _mm_unpacklo_epi8(next, zero),
                _mm_unpacklo_epi8(first, zero),
            );
            let high = _mm_sub_epi16(
                _mm_unpackhi_epi8(next, zero),
                _mm_unpackhi_epi8(first, zero),
            );
            // The low 16 product bits contain the entire correction modulo 256.
            let weights = _mm_loadu_si128(block.weights.as_ptr().cast());
            let low = _mm_mullo_epi16(low, _mm_unpacklo_epi8(weights, zero));
            let high = _mm_mullo_epi16(high, _mm_unpackhi_epi8(weights, zero));
            let correction = _mm_packus_epi16(_mm_srli_epi16::<8>(low), _mm_srli_epi16::<8>(high));
            _mm_storeu_si128(out.as_mut_ptr().cast(), _mm_add_epi8(first, correction));
        }
    }
}

/// # Safety
/// The CPU must support AVX2 and every block must address four source pixels.
#[target_feature(enable = "avx2")]
unsafe fn filter_avx2(blocks: &[[Block; 2]], source: &[Pixel], target: &mut [[[Pixel; 4]; 2]]) {
    let zero = _mm256_setzero_si256();

    for ([left, right], out) in blocks.iter().zip(target) {
        // SAFETY: both block spans are within source. Masks and weights each
        // have 16 bytes, and the output pair has 32 writable bytes.
        unsafe {
            let input = _mm256_set_m128i(
                _mm_loadu_si128(source.as_ptr().add(right.start).cast()),
                _mm_loadu_si128(source.as_ptr().add(left.start).cast()),
            );
            let first = _mm256_set_m128i(
                _mm_loadu_si128(right.first_mask.as_ptr().cast()),
                _mm_loadu_si128(left.first_mask.as_ptr().cast()),
            );
            let next = _mm256_set_m128i(
                _mm_loadu_si128(right.next_mask.as_ptr().cast()),
                _mm_loadu_si128(left.next_mask.as_ptr().cast()),
            );
            let weights = _mm256_set_m128i(
                _mm_loadu_si128(right.weights.as_ptr().cast()),
                _mm_loadu_si128(left.weights.as_ptr().cast()),
            );
            let out_pixels = mix_avx2(
                _mm256_shuffle_epi8(input, first),
                _mm256_shuffle_epi8(input, next),
                _mm256_unpacklo_epi8(weights, zero),
                _mm256_unpackhi_epi8(weights, zero),
            );
            _mm256_storeu_si256(out.as_mut_ptr().cast(), out_pixels);
        }
    }
}

/// Interpolate matching rows with an exact weight out of 256 toward `next`.
pub fn blend_rows(target: &mut [u8], first: &[u8], next: &[u8], weight: u8) {
    assert_eq!(target.len(), first.len());
    assert_eq!(target.len(), next.len());

    let vectorized = if target.len() >= 32 && std::is_x86_feature_detected!("avx2") {
        let (target, _) = target.as_chunks_mut::<32>();

        // SAFETY: detected AVX2. All three group slices have the same length.
        unsafe {
            let first = first.as_chunks::<32>().0;
            let next = next.as_chunks::<32>().0;

            if weight == 128 {
                blend_avx2::<true>(target, first, next, weight);
            } else {
                blend_avx2::<false>(target, first, next, weight);
            }
        }

        target.len() * 32
    } else {
        0
    };

    let first = &first[vectorized..];
    let next = &next[vectorized..];

    // Wrapped multiplication retains the high correction byte modulo 256.
    for ((pixel, &first), &next) in target[vectorized..].iter_mut().zip(first).zip(next) {
        let difference = u16::from(next).wrapping_sub(u16::from(first));
        let correction = (difference.wrapping_mul(u16::from(weight)) >> 8) as u8;
        *pixel = first.wrapping_add(correction);
    }
}

#[target_feature(enable = "avx2")]
fn blend_avx2<const MIDPOINT: bool>(
    target: &mut [[u8; 32]],
    first: &[[u8; 32]],
    next: &[[u8; 32]],
    weight: u8,
) {
    let weights = _mm256_set1_epi16(i16::from(weight));

    for ((out, first), next) in target.iter_mut().zip(first).zip(next) {
        // SAFETY: every input and output group has 32 bytes.
        unsafe {
            let first = _mm256_loadu_si256(first.as_ptr().cast());
            let next = _mm256_loadu_si256(next.as_ptr().cast());

            let pixels = if MIDPOINT {
                // AVX2 averages round up. Remove the carry where the sum is odd.
                let odd = _mm256_and_si256(_mm256_xor_si256(first, next), _mm256_set1_epi8(1));
                _mm256_sub_epi8(_mm256_avg_epu8(first, next), odd)
            } else {
                mix_avx2(first, next, weights, weights)
            };
            _mm256_storeu_si256(out.as_mut_ptr().cast(), pixels);
        }
    }
}

#[target_feature(enable = "avx2")]
fn mix_avx2(first: __m256i, next: __m256i, weights_low: __m256i, weights_high: __m256i) -> __m256i {
    let zero = _mm256_setzero_si256();
    let first_low = _mm256_unpacklo_epi8(first, zero);
    let first_high = _mm256_unpackhi_epi8(first, zero);
    let low = _mm256_sub_epi16(_mm256_unpacklo_epi8(next, zero), first_low);
    let high = _mm256_sub_epi16(_mm256_unpackhi_epi8(next, zero), first_high);
    let low = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(low, weights_low));
    let high = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(high, weights_high));

    _mm256_add_epi8(first, _mm256_packus_epi16(low, high))
}
