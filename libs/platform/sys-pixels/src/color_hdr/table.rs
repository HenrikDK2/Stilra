//! AVX2 evaluation of stilra-color's binned lookup tables (`Table` in
//! stilra-color `rows.rs`): one sample per ten-mantissa-bit bin of the `f32`
//! input, starting at 2^-32.
use core::arch::x86_64::*;

use super::GATHER_SCALE;
use crate::color::CODE_MAX_10;

/// Float bits dropped to form a table bin: 23 mantissa bits minus the ten
/// mantissa bits each bin keeps. Mirrors stilra-color's `Table` layout.
const TABLE_BIN_SHIFT: i32 = 13;

/// Bin of the first table sample, 2^-32: exponent bias 127 minus 32, times
/// the 2^10 bins per octave.
const TABLE_FIRST_BIN: i32 = (127 - 32) << 10;

/// Masks the float bits below the bin, the interpolation fraction.
const TABLE_FRACTION_MASK: i32 = (1 << TABLE_BIN_SHIFT) - 1;

/// Converts the masked fraction bits into [0, 1).
const TABLE_FRACTION_SCALE: f32 = 1. / (1 << TABLE_BIN_SHIFT) as f32;

/// 1 / 2^-32. Below the first bin, tables scale linearly from zero:
/// `table[0] * x / 2^-32`.
const TABLE_FIRST_INPUT_INVERSE: f32 = 4294967296.;

/// Table bin of eight nonnegative float bit patterns, relative to the first
/// sample. Negative bins lie below the table's first input, 2^-32.
#[target_feature(enable = "avx2")]
fn table_bin(bits: __m256i) -> __m256i {
    _mm256_sub_epi32(
        _mm256_srli_epi32::<TABLE_BIN_SHIFT>(bits),
        _mm256_set1_epi32(TABLE_FIRST_BIN),
    )
}

/// Clamp table bins to `0..=last`.
#[target_feature(enable = "avx2")]
fn clamp_bin(bin: __m256i, last: usize) -> __m256i {
    let last = _mm256_set1_epi32(i32::try_from(last).expect("a table index fits i32"));
    _mm256_max_epi32(_mm256_setzero_si256(), _mm256_min_epi32(bin, last))
}

/// Evaluate a binned table with linear interpolation inside each bin and
/// linear extrapolation from zero below the first bin. Negative inputs map
/// as zero. Scalar reference: stilra-color `Table::get`.
#[target_feature(enable = "avx2")]
pub(super) fn lookup(table: &[f32], values: __m256) -> __m256 {
    let bits = _mm256_castps_si256(_mm256_max_ps(values, _mm256_setzero_ps()));
    let bin = table_bin(bits);
    let index = clamp_bin(bin, table.len() - 2);
    let fraction = _mm256_mul_ps(
        _mm256_cvtepi32_ps(_mm256_and_si256(
            bits,
            _mm256_set1_epi32(TABLE_FRACTION_MASK),
        )),
        _mm256_set1_ps(TABLE_FRACTION_SCALE),
    );

    // SAFETY: index is clamped to 0..=len-2, so both adjacent samples exist.
    unsafe {
        let lower = _mm256_i32gather_ps::<GATHER_SCALE>(table.as_ptr(), index);
        let upper = _mm256_i32gather_ps::<GATHER_SCALE>(table.as_ptr().add(1), index);
        let interpolated =
            _mm256_add_ps(lower, _mm256_mul_ps(fraction, _mm256_sub_ps(upper, lower)));
        let extrapolated = _mm256_mul_ps(
            _mm256_castsi256_ps(bits),
            _mm256_set1_ps(table[0] * TABLE_FIRST_INPUT_INVERSE),
        );
        let below_table = _mm256_cmpgt_epi32(_mm256_setzero_si256(), bin);
        _mm256_blendv_ps(interpolated, extrapolated, _mm256_castsi256_ps(below_table))
    }
}

/// Encode linear light to rounded 10-bit PQ codes. Takes the bin's first
/// sample without interpolation: a PQ10 code changes by less than one across
/// a ten-mantissa-bit bin.
#[target_feature(enable = "avx2")]
pub(super) fn encode_code(table: &[f32], light: __m256) -> __m256i {
    // Zero must be the second operand: x86 vmaxps returns the second operand when
    // the first is NaN, mapping NaN and negative inputs to 0.0.
    let bits = _mm256_castps_si256(_mm256_max_ps(light, _mm256_setzero_ps()));
    let index = clamp_bin(table_bin(bits), table.len() - 1);

    // SAFETY: index is clamped to the nonempty encode table.
    let encoded = unsafe { _mm256_i32gather_ps::<GATHER_SCALE>(table.as_ptr(), index) };

    _mm256_cvttps_epi32(_mm256_add_ps(
        _mm256_mul_ps(encoded, _mm256_set1_ps(CODE_MAX_10)),
        _mm256_set1_ps(0.5),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_code_maps_nan_and_negative_to_zero() {
        if !std::arch::is_x86_feature_detected!("avx2") {
            return;
        }

        let table = [0.0f32, 0.25, 0.5, 1.0];
        let input = [
            f32::NAN,
            -1.0,
            -0.0,
            0.0,
            1.0,
            f32::NEG_INFINITY,
            f32::NAN,
            0.0,
        ];
        let mut out = [0i32; 8];

        // SAFETY: AVX2 is checked above and arrays hold 8 elements.
        unsafe {
            let light = _mm256_loadu_ps(input.as_ptr());
            let codes = encode_code(&table, light);
            _mm256_storeu_si256(out.as_mut_ptr().cast(), codes);
        }

        assert_eq!(out[0], 0);
        assert_eq!(out[1], 0);
        assert_eq!(out[2], 0);
        assert_eq!(out[3], 0);
        assert_eq!(out[5], 0);
        assert_eq!(out[6], 0);
        assert_eq!(out[4], 1023);
    }
}
