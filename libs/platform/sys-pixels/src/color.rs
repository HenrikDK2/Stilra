//! Optional eight-pixel kernels for stilra-color row converters, plus the
//! A2R10G10B10 packing shared with [`crate::color_hdr`].
//!
//! Kernels convert the longest prefix that is a multiple of eight pixels and
//! return its length; stilra-color converts the rest in scalar code.
use core::arch::x86_64::*;

/// Bit position of red and green in XRGB8888 words; blue is at zero.
const RED_SHIFT_8: i32 = 16;
const GREEN_SHIFT_8: i32 = 8;

/// Mask of one 8-bit channel code.
const CODE_MASK_8: i32 = 255;

/// Bit position of red and green in XRGB2101010 words; blue is at zero.
const RED_SHIFT_10: i32 = 20;
const GREEN_SHIFT_10: i32 = 10;

/// Mask of one 10-bit channel code.
pub(crate) const CODE_MASK_10: i32 = 1023;

/// Largest 10-bit channel code, as `f32`.
pub(crate) const CODE_MAX_10: f32 = 1023.;

/// Float bits dropped to form an SDR code-table bin: 23 mantissa bits minus
/// the seven mantissa bits each bin keeps.
const CODE_BIN_SHIFT: i32 = 16;

/// Mantissa bits below a bin edge.
const CODE_BIN_MASK: i32 = (1 << CODE_BIN_SHIFT) - 1;

/// Bin of the first code-table entry, 2^-32: exponent bias 127 minus 32,
/// times the 2^7 bins per octave.
const CODE_FIRST_BIN: i32 = (127 - 32) << 7;

/// Dither tile edge; `stilra_color::TILE`.
const DITHER_TILE: usize = 16;

/// Eight-bit code step in ten-bit codes and back.
const STEP_8: f32 = 255. / 1023.;
const STEP_10: f32 = 1023. / 255.;

/// Source-to-destination linear RGB matrix, one row per output channel.
type Matrix = [[f32; 3]; 3];

/// Convert opaque XRGB8888 words to XRGB2101010: decode each channel to
/// linear light, apply `matrix`, interpolate the unrounded output code in the binned
/// `codes` table and quantize with the dither thresholds in `window` (those of the first
/// pixel on, 32 entries repeating every 16). `eight` dithers at the eight-bit step.
/// Signature matches `stilra_color::SdrKernel`.
pub fn sdr(
    src: &[u32],
    dst: &mut [u32],
    (decode, matrix, codes): (&[f32; 256], &Matrix, &[f32]),
    window: &[f32; 2 * DITHER_TILE],
    eight: bool,
) -> usize {
    if !std::is_x86_feature_detected!("avx2") || codes.len() < 2 {
        return 0;
    }

    assert_eq!(src.len(), dst.len());

    // SAFETY: runtime detection establishes AVX2 support.
    unsafe { sdr_avx(src, dst, (decode, matrix, codes), window, eight) }
}

#[target_feature(enable = "avx2")]
fn sdr_avx(
    src: &[u32],
    dst: &mut [u32],
    (decode, matrix, codes): (&[f32; 256], &Matrix, &[f32]),
    window: &[f32; 2 * DITHER_TILE],
    eight: bool,
) -> usize {
    let codes = CodeTable::new(codes, eight);

    let source_blocks = src.as_chunks::<8>().0.iter();
    let destination_blocks = dst.as_chunks_mut::<8>().0;

    for (block, (source, destination)) in source_blocks.zip(destination_blocks).enumerate() {
        let start = block * 8 % DITHER_TILE;

        // SAFETY: `start` is 0 or 8, so the eight floats lie inside `window`, and `source`
        // holds eight `u32` pixels.
        let (threshold, words) = unsafe {
            (
                _mm256_loadu_ps(window.as_ptr().add(start)),
                _mm256_loadu_si256(source.as_ptr().cast()),
            )
        };
        let light = [
            decode_channel::<RED_SHIFT_8>(words, decode),
            decode_channel::<GREEN_SHIFT_8>(words, decode),
            decode_channel::<0>(words, decode),
        ];
        let [red, green, blue] = matrix.map(|row| codes.lookup(mix(light, row), threshold));

        // SAFETY: the unaligned store writes the eight words of `destination`.
        unsafe {
            _mm256_storeu_si256(
                destination.as_mut_ptr().cast(),
                pack_rgb10(red, green, blue),
            )
        };
    }

    src.len() / 8 * 8
}

/// Decode the 8-bit channel at `SHIFT` of eight pixels to linear light.
#[target_feature(enable = "avx2")]
fn decode_channel<const SHIFT: i32>(words: __m256i, decode: &[f32; 256]) -> __m256 {
    let shifted = if SHIFT == 0 {
        words
    } else {
        _mm256_srli_epi32::<SHIFT>(words)
    };
    let index = _mm256_and_si256(shifted, _mm256_set1_epi32(CODE_MASK_8));

    // SAFETY: every lane of `index` is masked to `0..=255`, inside `&[f32; 256]`.
    unsafe { _mm256_i32gather_ps::<4>(decode.as_ptr(), index) }
}

/// Dot product of linear RGB with one matrix row.
#[target_feature(enable = "avx2")]
fn mix(light: [__m256; 3], [red_weight, green_weight, blue_weight]: [f32; 3]) -> __m256 {
    let [red, green, blue] = light;
    _mm256_add_ps(
        _mm256_add_ps(
            _mm256_mul_ps(red, _mm256_set1_ps(red_weight)),
            _mm256_mul_ps(green, _mm256_set1_ps(green_weight)),
        ),
        _mm256_mul_ps(blue, _mm256_set1_ps(blue_weight)),
    )
}

/// Binned linear-light to unrounded output-code table, interpolated inside each bin.
struct CodeTable<'a> {
    codes: &'a [f32],
    /// Broadcast `codes.len() - 2`: the last bin that has an upper neighbour.
    last: __m256i,
    eight: bool,
}

impl<'a> CodeTable<'a> {
    /// `codes` has at least two entries.
    #[target_feature(enable = "avx2")]
    fn new(codes: &'a [f32], eight: bool) -> Self {
        let last =
            _mm256_set1_epi32(i32::try_from(codes.len() - 2).expect("a table of codes fits i32"));
        Self { codes, last, eight }
    }

    /// Dithered codes for eight linear values; bins clamp to the table and
    /// light below the first bin is black. Same arithmetic as the scalar path.
    #[target_feature(enable = "avx2")]
    fn lookup(&self, light: __m256, threshold: __m256) -> __m256i {
        let bits = _mm256_castps_si256(light);
        let bin = _mm256_sub_epi32(
            _mm256_srli_epi32::<CODE_BIN_SHIFT>(bits),
            _mm256_set1_epi32(CODE_FIRST_BIN),
        );
        let below = _mm256_castsi256_ps(_mm256_cmpgt_epi32(_mm256_setzero_si256(), bin));
        let index = _mm256_min_epi32(self.last, _mm256_max_epi32(bin, _mm256_setzero_si256()));
        let fraction = _mm256_mul_ps(
            _mm256_cvtepi32_ps(_mm256_and_si256(bits, _mm256_set1_epi32(CODE_BIN_MASK))),
            _mm256_set1_ps(1. / (1 << CODE_BIN_SHIFT) as f32),
        );

        // SAFETY: indices are clamped to 0..=codes.len() - 2, so the entry and its
        // successor exist.
        let (low, high) = unsafe {
            (
                _mm256_i32gather_ps::<4>(self.codes.as_ptr(), index),
                _mm256_i32gather_ps::<4>(self.codes.as_ptr().add(1), index),
            )
        };

        let signal = _mm256_add_ps(low, _mm256_mul_ps(_mm256_sub_ps(high, low), fraction));
        let signal = _mm256_min_ps(signal, _mm256_set1_ps(CODE_MAX_10));
        let signal = _mm256_andnot_ps(below, signal);

        if self.eight {
            let scaled = _mm256_mul_ps(signal, _mm256_set1_ps(STEP_8));
            let code = _mm256_cvttps_epi32(_mm256_add_ps(scaled, threshold));
            let code = _mm256_min_epi32(code, _mm256_set1_epi32(255));

            _mm256_cvtps_epi32(_mm256_mul_ps(
                _mm256_cvtepi32_ps(code),
                _mm256_set1_ps(STEP_10),
            ))
        } else {
            let code = _mm256_cvttps_epi32(_mm256_add_ps(signal, threshold));

            _mm256_min_epi32(code, _mm256_set1_epi32(CODE_MASK_10))
        }
    }
}

/// Pack 10-bit red, green and blue codes into XRGB2101010 words.
#[target_feature(enable = "avx2")]
pub(crate) fn pack_rgb10(red: __m256i, green: __m256i, blue: __m256i) -> __m256i {
    _mm256_or_si256(
        _mm256_slli_epi32::<RED_SHIFT_10>(red),
        _mm256_or_si256(_mm256_slli_epi32::<GREEN_SHIFT_10>(green), blue),
    )
}

/// Split eight XRGB2101010 words into red, green and blue codes.
#[target_feature(enable = "avx2")]
pub(crate) fn rgb10_codes(words: __m256i) -> [__m256i; 3] {
    [
        _mm256_srli_epi32::<RED_SHIFT_10>(words),
        _mm256_srli_epi32::<GREEN_SHIFT_10>(words),
        words,
    ]
    .map(|channel| _mm256_and_si256(channel, _mm256_set1_epi32(CODE_MASK_10)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdr_gather_decodes_each_channel_independently() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let mut decode = [0.0f32; 256];
        for (i, slot) in decode.iter_mut().enumerate() {
            *slot = i as f32 / 255.0;
        }
        let identity: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let codes = vec![CODE_MAX_10; 4096];
        let window = [0.5f32; 2 * DITHER_TILE];
        let src = [
            0x00ff_0000,
            0x0000_ff00,
            0x0000_00ff,
            0x0000_0000,
            0xffff_ffff,
            0x0080_0000,
            0x0000_8000,
            0x0000_0080,
        ];
        let mut dst = [0u32; 8];
        assert_eq!(
            sdr(&src, &mut dst, (&decode, &identity, &codes), &window, false),
            8
        );
        assert_eq!(dst[0], (1023 << 20));
        assert_eq!(dst[1], (1023 << 10));
        assert_eq!(dst[2], 1023);
        assert_eq!(dst[3], 0);
        assert_eq!(dst[4], (1023 << 20) | (1023 << 10) | 1023);
    }
}
