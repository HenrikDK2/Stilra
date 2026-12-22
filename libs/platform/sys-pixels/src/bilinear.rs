//! Exact fixed-point SIMD for groups of four horizontally resampled pixels.

use core::arch::x86_64::*;

type Pixel = [u8; 4];

/// Horizontal taps prepared once for repeated rows. Each pair of output
/// pixels must read from four adjacent source pixels.
///
/// ```text
/// use stilra_sys_pixels::bilinear::HorizontalFilter;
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
    split_input: bool,
    avx2: bool,
}

#[derive(Clone, Copy, Default)]
struct Block {
    starts: [u32; 2],
    masks: [[u8; 16]; 2],
    weights: [[u8; 2]; 4],
}

impl Block {
    fn new(source_width: usize, taps: [(usize, usize, u8); 4]) -> Option<Self> {
        let last_start = source_width - 4;
        let first_start = taps[0].0.min(last_start);
        let first_span = first_start..first_start + 4;
        let shared = taps[2..].iter().all(|&(first, next, weight)| {
            first_span.contains(&first) && (weight == 0 || first_span.contains(&next))
        });

        let second_start = if shared {
            first_start
        } else {
            taps[2].0.min(last_start)
        };
        let starts = [first_start, second_start];
        let mut masks = [[0; 16]; 2];
        let mut weights = [[0; 2]; 4];

        for (index, (first, next, weight)) in taps.into_iter().enumerate() {
            let group = index / 2;
            let start = starts[group];

            // Repeat the first sample when its full weight would need nine bits.
            let (next, weight) = if weight == 0 {
                (first, 1)
            } else {
                (next, weight)
            };

            if !(start..start + 4).contains(&first) || !(start..start + 4).contains(&next) {
                return None;
            }

            weights[index] = [weight.wrapping_neg(), weight];

            for channel in 0..4 {
                let lane = (index % 2 * 4 + channel) * 2;
                masks[group][lane] = ((first - start) * 4 + channel) as u8;
                masks[group][lane + 1] = ((next - start) * 4 + channel) as u8;
            }
        }

        Some(Self {
            starts: starts.map(|start| start as u32),
            masks,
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
        if !(4..=u32::MAX as usize).contains(&source_width)
            || !std::is_x86_feature_detected!("ssse3")
        {
            return None;
        }

        let mut blocks = [Block::default(); CAPACITY];
        let mut len = 0;
        let mut split_input = false;

        for taps in groups {
            let block = Block::new(source_width, taps)?;
            split_input |= block.starts[0] != block.starts[1];
            *blocks.get_mut(len)? = block;
            len += 1;
        }

        let avx2 = std::is_x86_feature_detected!("avx2");

        if avx2 {
            // Each AVX2 vector uses one mask from each block. Interleave the
            // masks once and leave an odd SSSE3 tail in its original order.
            for [left, right] in blocks[..len].as_chunks_mut::<2>().0 {
                core::mem::swap(&mut left.masks[1], &mut right.masks[0]);
            }
        }

        Some(Self {
            blocks,
            len,
            source_width,
            split_input,
            avx2,
        })
    }

    /// Returns false and leaves the destination alone if the slices do not fit.
    pub fn filter(&self, source: &[Pixel], target: &mut [[Pixel; 4]]) -> bool {
        if source.len() < self.source_width || target.len() != self.len {
            return false;
        }

        let blocks = &self.blocks[..self.len];

        // SAFETY: construction verified the instruction sets and each
        // four-pixel source span, and interleaved pairs when AVX2 is enabled.
        // The size checks cover every read and output block.
        unsafe {
            if self.split_input {
                filter_blocks::<true>(blocks, source, target, self.avx2);
            } else {
                filter_blocks::<false>(blocks, source, target, self.avx2);
            }
        }

        true
    }
}

/// # Safety
/// The CPU must support SSSE3 and each start must address four source pixels.
/// If `avx2` is true, the CPU must support AVX2 and paired masks must be interleaved.
unsafe fn filter_blocks<const SPLIT_INPUT: bool>(
    blocks: &[Block],
    source: &[Pixel],
    target: &mut [[Pixel; 4]],
    avx2: bool,
) {
    // SAFETY: the caller checked source spans and the selected instruction set.
    unsafe {
        if avx2 && blocks.len() >= 2 {
            let (pairs, tail) = blocks.as_chunks::<2>();
            let (out, out_tail) = target.as_chunks_mut::<2>();
            filter_avx2::<SPLIT_INPUT>(pairs, source, out);
            filter_ssse3::<SPLIT_INPUT>(tail, source, out_tail);
        } else {
            filter_ssse3::<SPLIT_INPUT>(blocks, source, target);
        }
    }
}

/// # Safety
/// The CPU must support SSSE3 and each start must address four source pixels.
#[target_feature(enable = "ssse3")]
unsafe fn filter_ssse3<const SPLIT_INPUT: bool>(
    blocks: &[Block],
    source: &[Pixel],
    target: &mut [[Pixel; 4]],
) {
    let bias = _mm_set1_epi8(i8::MIN);
    // Repeat each coefficient pair for four channels.
    let low_indices = _mm_setr_epi16(
        0x0100, 0x0100, 0x0100, 0x0100, 0x0302, 0x0302, 0x0302, 0x0302,
    );
    let high_indices = _mm_add_epi8(low_indices, _mm_set1_epi8(4));
    let half = _mm_set1_epi16(128);

    for (block, out) in blocks.iter().zip(target) {
        // SAFETY: the source spans, masks and output have 16 bytes each.
        // The coefficient load reads eight bytes from the block's weights.
        unsafe {
            let [first, second] = block.starts.map(|start| start as usize);
            let low_input = _mm_loadu_si128(source.as_ptr().add(first).cast());

            let high_input = if SPLIT_INPUT {
                _mm_loadu_si128(source.as_ptr().add(second).cast())
            } else {
                low_input
            };
            let low = _mm_shuffle_epi8(
                _mm_xor_si128(low_input, bias),
                _mm_loadu_si128(block.masks[0].as_ptr().cast()),
            );
            let high = _mm_shuffle_epi8(
                _mm_xor_si128(high_input, bias),
                _mm_loadu_si128(block.masks[1].as_ptr().cast()),
            );
            let weights = _mm_loadl_epi64(block.weights.as_ptr().cast());
            let low = _mm_maddubs_epi16(_mm_shuffle_epi8(weights, low_indices), low);
            let high = _mm_maddubs_epi16(_mm_shuffle_epi8(weights, high_indices), high);
            let low = _mm_srai_epi16::<8>(_mm_add_epi16(low, half));
            let high = _mm_srai_epi16::<8>(_mm_add_epi16(high, half));
            let pixels = _mm_packs_epi16(low, high);
            _mm_storeu_si128(out.as_mut_ptr().cast(), _mm_xor_si128(pixels, bias));
        }
    }
}

/// # Safety
/// The CPU must support AVX2 and each start must address four source pixels.
/// Each block pair must have its masks interleaved across the blocks.
#[target_feature(enable = "avx2")]
unsafe fn filter_avx2<const SPLIT_INPUT: bool>(
    blocks: &[[Block; 2]],
    source: &[Pixel],
    target: &mut [[[Pixel; 4]; 2]],
) {
    let bias = _mm256_set1_epi8(i8::MIN);
    // Both lanes see all eight coefficient pairs. Select the left block's
    // pairs in the low lane and the right block's pairs in the high lane.
    let low_indices = _mm256_setr_epi16(
        0x0100, 0x0100, 0x0100, 0x0100, 0x0302, 0x0302, 0x0302, 0x0302, 0x0908, 0x0908, 0x0908,
        0x0908, 0x0b0a, 0x0b0a, 0x0b0a, 0x0b0a,
    );
    let high_indices = _mm256_add_epi8(low_indices, _mm256_set1_epi8(4));

    for ([left, right], out) in blocks.iter().zip(target) {
        // SAFETY: both block spans are within source. Each mask array and
        // output pair has 32 bytes. Each coefficient load reads eight bytes.
        unsafe {
            let low_input = _mm256_set_m128i(
                _mm_loadu_si128(source.as_ptr().add(right.starts[0] as usize).cast()),
                _mm_loadu_si128(source.as_ptr().add(left.starts[0] as usize).cast()),
            );

            let high_input = if SPLIT_INPUT {
                _mm256_set_m128i(
                    _mm_loadu_si128(source.as_ptr().add(right.starts[1] as usize).cast()),
                    _mm_loadu_si128(source.as_ptr().add(left.starts[1] as usize).cast()),
                )
            } else {
                low_input
            };
            let low_mask = _mm256_loadu_si256(left.masks.as_ptr().cast());
            let high_mask = _mm256_loadu_si256(right.masks.as_ptr().cast());
            let left_weights = _mm_loadl_epi64(left.weights.as_ptr().cast());
            let right_weights = _mm_loadl_epi64(right.weights.as_ptr().cast());
            let weights =
                _mm256_broadcastsi128_si256(_mm_unpacklo_epi64(left_weights, right_weights));
            let low_weights = _mm256_shuffle_epi8(weights, low_indices);
            let high_weights = _mm256_shuffle_epi8(weights, high_indices);
            let low = _mm256_shuffle_epi8(_mm256_xor_si256(low_input, bias), low_mask);
            let high = _mm256_shuffle_epi8(_mm256_xor_si256(high_input, bias), high_mask);
            let out_pixels = mix_avx2(low, high, low_weights, high_weights);
            _mm256_storeu_si256(out.as_mut_ptr().cast(), out_pixels);
        }
    }
}

/// Interpolate matching rows with an exact weight out of 256 toward `next`, rounded.
pub fn blend_rows(target: &mut [u8], first: &[u8], next: &[u8], weight: u8) {
    assert_eq!(target.len(), first.len());
    assert_eq!(target.len(), next.len());

    if weight == 0 {
        target.copy_from_slice(first);
        return;
    }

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
        let correction = (difference.wrapping_mul(u16::from(weight)).wrapping_add(128) >> 8) as u8;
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
    let weights = _mm256_set1_epi16(i16::from_le_bytes([weight.wrapping_neg(), weight]));
    let bias = _mm256_set1_epi8(i8::MIN);

    for ((out, first), next) in target.iter_mut().zip(first).zip(next) {
        // SAFETY: every input and output group has 32 bytes.
        unsafe {
            let first = _mm256_loadu_si256(first.as_ptr().cast());
            let next = _mm256_loadu_si256(next.as_ptr().cast());

            let pixels = if MIDPOINT {
                // AVX2 averages round a half up, as the weighted blend does.
                _mm256_avg_epu8(first, next)
            } else {
                let first = _mm256_xor_si256(first, bias);
                let next = _mm256_xor_si256(next, bias);
                let low = _mm256_unpacklo_epi8(first, next);
                let high = _mm256_unpackhi_epi8(first, next);
                mix_avx2(low, high, weights, weights)
            };
            _mm256_storeu_si256(out.as_mut_ptr().cast(), pixels);
        }
    }
}

#[target_feature(enable = "avx2")]
fn mix_avx2(low: __m256i, high: __m256i, low_weights: __m256i, high_weights: __m256i) -> __m256i {
    // Signed samples are biased by -128. The weights sum to 256, so every
    // product sum plus the half that rounds it fits i16.
    let half = _mm256_set1_epi16(128);
    let round = |sum| _mm256_srai_epi16::<8>(_mm256_add_epi16(sum, half));
    let low = round(_mm256_maddubs_epi16(low_weights, low));
    let high = round(_mm256_maddubs_epi16(high_weights, high));
    let pixels = _mm256_packs_epi16(low, high);

    _mm256_xor_si256(pixels, _mm256_set1_epi8(i8::MIN))
}
