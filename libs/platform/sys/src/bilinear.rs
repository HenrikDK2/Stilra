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
    weights: [u16; 16],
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
                weights[lane] = u16::from(weight);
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

        // SAFETY: construction verified SSSE3 support. Each block reads four
        // pixels within source_width, and each target contains four pixels.
        unsafe {
            filter_ssse3(&self.blocks[..self.len], source, target);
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
            let low = _mm_mullo_epi16(low, _mm_loadu_si128(block.weights[..8].as_ptr().cast()));
            let high = _mm_mullo_epi16(high, _mm_loadu_si128(block.weights[8..].as_ptr().cast()));
            let correction = _mm_packus_epi16(_mm_srli_epi16::<8>(low), _mm_srli_epi16::<8>(high));
            _mm_storeu_si128(out.as_mut_ptr().cast(), _mm_add_epi8(first, correction));
        }
    }
}
