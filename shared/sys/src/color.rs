//! Optional eight-pixel kernels for shared-color row converters, plus the
//! A2R10G10B10 packing shared with [`crate::color_hdr`].
//!
//! Kernels convert the longest prefix that is a multiple of eight pixels and
//! return its length; shared-color converts the rest in scalar code.
use core::arch::x86_64::*;

/// Bit position of red and green in XRGB8888 words; blue is at zero.
const CHANNEL_SHIFTS_8: [u32; 3] = [16, 8, 0];

/// Mask of one 8-bit channel code.
const CODE_MASK_8: u32 = 255;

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

/// Bin of the first code-table entry, 2^-32: exponent bias 127 minus 32,
/// times the 2^7 bins per octave.
const CODE_FIRST_BIN: i32 = (127 - 32) << 7;

/// Source-to-destination linear RGB matrix, one row per output channel.
type Matrix = [[f32; 3]; 3];

/// Convert opaque XRGB8888 words to XRGB2101010: decode each channel to
/// linear light, apply `matrix`, and look up output codes in the binned
/// `codes` table. Signature matches `shared_color::SdrKernel`.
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
    let codes = CodeTable::new(codes);

    let source_blocks = src.as_chunks::<8>().0.iter();
    let destination_blocks = dst.as_chunks_mut::<8>().0;

    for (source, destination) in source_blocks.zip(destination_blocks) {
        let light = CHANNEL_SHIFTS_8.map(|shift| decode_channel(source, shift, decode));
        let [red, green, blue] = matrix.map(|row| codes.lookup(mix(light, row)));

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

/// Decode the 8-bit channel at `shift` of eight pixels to linear light.
#[target_feature(enable = "avx2")]
fn decode_channel(pixels: &[u32; 8], shift: u32, decode: &[f32; 256]) -> __m256 {
    let lanes = pixels.map(|pixel| decode[((pixel >> shift) & CODE_MASK_8) as usize]);

    // SAFETY: the unaligned load reads the eight floats of `lanes`.
    unsafe { _mm256_loadu_ps(lanes.as_ptr()) }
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

/// Binned linear-light to output-code table.
struct CodeTable<'a> {
    codes: &'a [i32],
    /// Broadcast `codes.len() - 1`; `codes` is nonempty.
    last: __m256i,
}

impl<'a> CodeTable<'a> {
    #[target_feature(enable = "avx2")]
    fn new(codes: &'a [i32]) -> Self {
        let last = _mm256_set1_epi32(i32::try_from(codes.len() - 1).unwrap());
        Self { codes, last }
    }

    /// Codes for eight linear values; bins clamp to the table.
    #[target_feature(enable = "avx2")]
    fn lookup(&self, light: __m256) -> __m256i {
        let bin = _mm256_sub_epi32(
            _mm256_srli_epi32::<CODE_BIN_SHIFT>(_mm256_castps_si256(light)),
            _mm256_set1_epi32(CODE_FIRST_BIN),
        );
        let index = _mm256_min_epi32(self.last, _mm256_max_epi32(bin, _mm256_setzero_si256()));

        let mut indices = [0i32; 8];

        // SAFETY: the unaligned store writes the eight lanes of `indices`.
        unsafe { _mm256_storeu_si256(indices.as_mut_ptr().cast(), index) };

        // SAFETY: indices are clamped to 0..=codes.len() - 1.
        let lanes = indices.map(|index| unsafe { *self.codes.get_unchecked(index as usize) });

        // SAFETY: the unaligned load reads the eight lanes of `lanes`.
        unsafe { _mm256_loadu_si256(lanes.as_ptr().cast()) }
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
