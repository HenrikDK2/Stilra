//! AVX2 kernels for shared-color rows that convert to PQ output with shared
//! primaries: decode, optional BT.2390 tone mapping, optional premultiplied
//! coverage blending, and PQ encoding into A2R10G10B10 words.
//!
//! Each kernel converts the longest prefix that is a multiple of eight pixels
//! and returns its length. shared-color converts the remaining tail in scalar
//! code, and the whole row when AVX2 is missing (the kernels return zero).
use core::arch::x86_64::*;

use crate::color::{pack_rgb10, rgb10_codes};
use table::{encode_code, lookup};

mod table;

/// Pixels converted per AVX2 block.
const LANES: usize = 8;

/// Gather scale for `f32` and `u32` tables: indices count four-byte elements.
const GATHER_SCALE: i32 = 4;

/// Decode table length for 8-bit and 10-bit channel codes.
const DECODE_LEN_8: usize = 256;
const DECODE_LEN_10: usize = 1024;

/// Straight-alpha decode table length: one decode table per alpha value
/// (256 alpha values for ARGB8888, four for ARGB2101010).
const STRAIGHT_LEN_8: usize = 256 * 256;
const STRAIGHT_LEN_10: usize = 4 * 1024;

/// Bit position of the alpha field in ARGB8888 and ARGB2101010 words.
const ALPHA_SHIFT_8: i32 = 24;
const ALPHA_SHIFT_10: i32 = 30;

/// Largest alpha value of ARGB8888 and ARGB2101010, as `f32`.
const ALPHA_MAX_8: f32 = 255.;
const ALPHA_MAX_10: f32 = 3.;

/// Decode, straight-alpha decode, tone-map and encode tables, respectively.
/// Same layout as `shared_color::HdrTables`.
pub type Tables<'a> = (&'a [f32], &'a [f32], &'a [f32], &'a [f32]);

/// Lookup tables built by shared-color for one transform.
#[derive(Clone, Copy)]
struct LookupTables<'a> {
    /// Source signal to linear light, indexed by channel code. 256 entries for
    /// 8-bit channels, 1024 for 10-bit channels.
    decode: &'a [f32],
    /// Premultiplied source to straight linear light, indexed by
    /// `alpha << BITS | code`.
    straight: &'a [f32],
    /// Luminance to tone-mapped luminance in binned layout. Empty disables
    /// tone mapping; otherwise at least two samples.
    tone: &'a [f32],
    /// Linear light to PQ signal in [0, 1] in binned layout. At least two samples.
    encode: &'a [f32],
}

impl<'a> From<Tables<'a>> for LookupTables<'a> {
    fn from((decode, straight, tone, encode): Tables<'a>) -> Self {
        Self {
            decode,
            straight,
            tone,
            encode,
        }
    }
}

/// What converted pixels are composited over before encoding.
#[derive(Clone, Copy)]
enum Backdrop<'a> {
    /// `None`: opaque source, no blending. `Some`: linear destination RGB.
    Constant(Option<[f32; 3]>),
    /// Per-pixel PQ10 backdrop words, decoded through a 1024-entry table.
    Row {
        decode: &'a [f32],
        /// Backdrop words, same length as the destination. `None` blends over
        /// the destination row itself.
        pixels: Option<&'a [u32]>,
    },
}

impl Backdrop<'_> {
    /// Whether source pixels carry coverage that needs blending.
    fn blends(self) -> bool {
        !matches!(self, Backdrop::Constant(None))
    }
}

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

/// Convert XRGB/ARGB source words to PQ10, blending over a constant linear
/// backdrop when `backdrop` is set. Signature matches `shared_color::HdrKernel`.
pub fn hdr(
    src: &[u32],
    dst: &mut [u32],
    tables: Tables<'_>,
    luminance_weights: [f32; 3],
    peak: f32,
    backdrop: Option<[f32; 3]>,
) -> usize {
    let backdrop = Backdrop::Constant(backdrop);
    dispatch(src, dst, tables.into(), luminance_weights, peak, backdrop)
}

/// Convert ARGB source words to PQ10, blending over PQ10 backdrop words
/// (`backdrop_pixels`, or `dst` itself when `None`) decoded through
/// `backdrop_decode`. Signature matches `shared_color::HdrOverKernel`.
#[expect(
    clippy::too_many_arguments,
    reason = "signature fixed by the shared_color::HdrOverKernel function pointer type"
)]
pub fn hdr_over(
    src: &[u32],
    dst: &mut [u32],
    tables: Tables<'_>,
    luminance_weights: [f32; 3],
    peak: f32,
    backdrop_decode: &[f32],
    backdrop_pixels: Option<&[u32]>,
) -> usize {
    assert_eq!(backdrop_decode.len(), DECODE_LEN_10);

    if let Some(row) = backdrop_pixels {
        assert_eq!(row.len(), dst.len());
    }

    let backdrop = Backdrop::Row {
        decode: backdrop_decode,
        pixels: backdrop_pixels,
    };

    dispatch(src, dst, tables.into(), luminance_weights, peak, backdrop)
}

/// Check table lengths and run the kernel for the source bit depth.
fn dispatch(
    src: &[u32],
    dst: &mut [u32],
    tables: LookupTables<'_>,
    luminance_weights: [f32; 3],
    peak: f32,
    backdrop: Backdrop<'_>,
) -> usize {
    if !std::is_x86_feature_detected!("avx2") {
        return 0;
    }

    assert_eq!(src.len(), dst.len());
    let ten_bit = tables.decode.len() == DECODE_LEN_10;
    assert!(ten_bit || tables.decode.len() == DECODE_LEN_8);

    let straight_len = if ten_bit {
        STRAIGHT_LEN_10
    } else {
        STRAIGHT_LEN_8
    };
    assert_eq!(tables.straight.len(), straight_len);
    assert!(tables.tone.is_empty() || tables.tone.len() >= 2);
    assert!(tables.encode.len() >= 2);

    // SAFETY: runtime detection establishes AVX2 support. hdr_avx relies on
    // the table lengths asserted above and on src.len() == dst.len().
    unsafe {
        if ten_bit {
            hdr_avx::<10>(src, dst, tables, luminance_weights, peak, backdrop)
        } else {
            hdr_avx::<8>(src, dst, tables, luminance_weights, peak, backdrop)
        }
    }
}

/// Convert every complete eight-pixel block of `src` into `dst`.
///
/// `BITS` is the source channel width (8 for ARGB8888, 10 for ARGB2101010).
/// Callers guarantee `src.len() == dst.len()` and the table lengths checked
/// by [`dispatch`]. `luminance_weights` is the Y row of the destination
/// RGB-to-XYZ matrix; `peak` is the display peak in linear light.
///
/// Inputs stay separate parameters: bundling them in one by-value struct
/// measured 5% slower on `hdr_over` rows.
#[target_feature(enable = "avx2")]
fn hdr_avx<const BITS: i32>(
    src: &[u32],
    dst: &mut [u32],
    tables: LookupTables<'_>,
    luminance_weights: [f32; 3],
    peak: f32,
    backdrop: Backdrop<'_>,
) -> usize {
    let peak = _mm256_set1_ps(peak);

    let source_blocks = src.as_chunks::<LANES>().0.iter();
    let destination_blocks = dst.as_chunks_mut::<LANES>().0;

    for (block, (source, destination)) in source_blocks.zip(destination_blocks).enumerate() {
        // SAFETY: the unaligned load reads the eight words of `source`.
        let pixels = unsafe { _mm256_loadu_si256(source.as_ptr().cast()) };
        let alpha = alpha_codes::<BITS>(pixels);

        let light = decode_light::<BITS>(pixels, alpha, tables, backdrop.blends());

        let light = if tables.tone.is_empty() {
            light
        } else {
            tone_map(light, tables.tone, luminance_weights, peak)
        };

        let coverage = coverage::<BITS>(alpha);
        let background = backdrop_light(backdrop, block, destination);
        let [red, green, blue] = std::array::from_fn(|channel| {
            let mut value = light[channel];

            if let Some(background) = background {
                value = blend_over(value, coverage, background[channel]);
            }

            encode_code(tables.encode, value)
        });

        // SAFETY: the unaligned store writes the eight words of `destination`.
        unsafe {
            _mm256_storeu_si256(
                destination.as_mut_ptr().cast(),
                pack_rgb10(red, green, blue),
            )
        };
    }

    src.len() / LANES * LANES
}

/// Extract the alpha field of eight source words.
#[target_feature(enable = "avx2")]
fn alpha_codes<const BITS: i32>(pixels: __m256i) -> __m256i {
    if BITS == 10 {
        _mm256_srli_epi32::<ALPHA_SHIFT_10>(pixels)
    } else {
        _mm256_srli_epi32::<ALPHA_SHIFT_8>(pixels)
    }
}

/// Coverage in [0, 1] from alpha codes.
#[target_feature(enable = "avx2")]
fn coverage<const BITS: i32>(alpha: __m256i) -> __m256 {
    let alpha_max = if BITS == 10 {
        ALPHA_MAX_10
    } else {
        ALPHA_MAX_8
    };
    _mm256_div_ps(_mm256_cvtepi32_ps(alpha), _mm256_set1_ps(alpha_max))
}

/// Decode red, green and blue codes to linear light. Blended sources are
/// premultiplied, so they use the straight-alpha table to undo coverage.
#[target_feature(enable = "avx2")]
fn decode_light<const BITS: i32>(
    pixels: __m256i,
    alpha: __m256i,
    tables: LookupTables<'_>,
    premultiplied: bool,
) -> [__m256; 3] {
    let channels = [
        _mm256_srli_epi32::<BITS>(_mm256_srli_epi32::<BITS>(pixels)),
        _mm256_srli_epi32::<BITS>(pixels),
        pixels,
    ];
    channels.map(|channel| {
        let code = _mm256_and_si256(channel, _mm256_set1_epi32((1 << BITS) - 1));

        // SAFETY: code < 2^BITS indexes the 2^BITS-entry decode table. The
        // alpha field holds 32 - 3 * BITS bits, so `alpha << BITS | code` is
        // below 2^(32 - 2 * BITS), the straight table length. dispatch
        // asserts both lengths.
        unsafe {
            if premultiplied {
                let index = _mm256_or_si256(code, _mm256_slli_epi32::<BITS>(alpha));
                _mm256_i32gather_ps::<GATHER_SCALE>(tables.straight.as_ptr(), index)
            } else {
                _mm256_i32gather_ps::<GATHER_SCALE>(tables.decode.as_ptr(), code)
            }
        }
    })
}

/// Tone map by luminance, keeping chromaticity, then compress colors whose
/// largest channel still exceeds the display peak.
#[target_feature(enable = "avx2")]
fn tone_map(light: [__m256; 3], tone: &[f32], weights: [f32; 3], peak: __m256) -> [__m256; 3] {
    let weighted: [__m256; 3] = std::array::from_fn(|channel| {
        _mm256_mul_ps(light[channel], _mm256_set1_ps(weights[channel]))
    });
    let luminance = _mm256_add_ps(_mm256_add_ps(weighted[0], weighted[1]), weighted[2]);
    let mapped = lookup(tone, luminance);

    let scaled = light.map(|value| {
        _mm256_div_ps(
            _mm256_mul_ps(value, mapped),
            _mm256_max_ps(luminance, _mm256_set1_ps(f32::MIN_POSITIVE)),
        )
    });

    // Black input has no chromaticity: use the mapped luminance as gray.
    let is_black = _mm256_cmp_ps::<_CMP_EQ_OQ>(luminance, _mm256_setzero_ps());
    let scaled = scaled.map(|value| _mm256_blendv_ps(value, mapped, is_black));

    compress_above_peak(scaled, mapped, peak)
}

/// Pull channels toward the neutral `min(mapped, peak)` so the largest one
/// lands on `peak`. Pixels whose largest channel is within peak are kept.
#[target_feature(enable = "avx2")]
fn compress_above_peak(light: [__m256; 3], mapped: __m256, peak: __m256) -> [__m256; 3] {
    let zero = _mm256_setzero_ps();
    let one = _mm256_set1_ps(1.);

    let largest = _mm256_max_ps(light[0], _mm256_max_ps(light[1], light[2]));
    let neutral = _mm256_min_ps(mapped, peak);
    let scale = _mm256_div_ps(_mm256_sub_ps(peak, neutral), _mm256_sub_ps(largest, mapped));
    let exceeds_peak = _mm256_cmp_ps::<_CMP_GT_OQ>(largest, peak);

    light.map(|value| {
        let offset = _mm256_mul_ps(_mm256_min_ps(scale, one), _mm256_sub_ps(value, mapped));
        let compressed = _mm256_min_ps(peak, _mm256_max_ps(zero, _mm256_add_ps(neutral, offset)));
        _mm256_blendv_ps(value, compressed, exceeds_peak)
    })
}

/// Linear backdrop light for one block, or `None` when nothing is blended.
#[target_feature(enable = "avx2")]
fn backdrop_light(
    backdrop: Backdrop<'_>,
    block: usize,
    destination: &[u32; LANES],
) -> Option<[__m256; 3]> {
    match backdrop {
        Backdrop::Constant(value) => value.map(|rgb| rgb.map(|channel| _mm256_set1_ps(channel))),
        Backdrop::Row { decode, pixels } => {
            let words =
                pixels.map_or_else(|| destination.as_ptr(), |row| row[block * LANES..].as_ptr());

            // SAFETY: `words` points at eight readable words: either the
            // current destination block, or this block's offset into `row`,
            // which has dst.len() words (asserted in hdr_over). Masked codes
            // are below 1024, the decode length asserted in hdr_over.
            unsafe {
                let words = _mm256_loadu_si256(words.cast());
                Some(
                    rgb10_codes(words)
                        .map(|code| _mm256_i32gather_ps::<GATHER_SCALE>(decode.as_ptr(), code)),
                )
            }
        }
    }
}

/// Composite straight `light` with `coverage` over opaque `background`.
#[target_feature(enable = "avx2")]
fn blend_over(light: __m256, coverage: __m256, background: __m256) -> __m256 {
    _mm256_add_ps(
        _mm256_mul_ps(coverage, light),
        _mm256_mul_ps(_mm256_sub_ps(_mm256_set1_ps(1.), coverage), background),
    )
}
