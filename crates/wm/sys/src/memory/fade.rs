//! Cross-fades between two opaque XRGB frames written into the output mapping.

use super::OutputMemory;

use core::arch::x86_64::*;

/// Fade weights are fractions of 256: 0 keeps the old frame, 256 shows the new one.
const FULL_WEIGHT: u32 = 256;

/// Red and blue bytes of an XRGB pixel, eight bits of headroom between them.
const RED_BLUE: u32 = 0x00ff_00ff;

/// Green byte of an XRGB pixel.
const GREEN: u32 = 0x0000_ff00;

/// Alpha byte of an opaque pixel.
const OPAQUE_ALPHA: u32 = 0xff00_0000;

impl OutputMemory {
    /// Fill each row of `width` pixels with its first pixel faded by `weight` out of 256.
    pub fn fade_stripes(&mut self, old: &[u32], new: &[u32], weight: u32, width: usize) {
        assert!(weight <= FULL_WEIGHT && old.len() == new.len() && old.len() <= self.0.len / 4);

        let dst = self.0.base as *mut u32;

        for (y, (old_row, new_row)) in old.chunks(width).zip(new.chunks(width)).enumerate() {
            let color = mix_opaque(old_row[0], new_row[0], weight);

            for x in 0..old_row.len() {
                // SAFETY: row and column index lies within the checked output extent.
                unsafe { dst.add(y * width + x).write(color) };
            }
        }
    }

    /// Interpolate opaque RGB pixels with an eight-bit fractional `weight` out of 256.
    pub fn fade(&mut self, old: &[u32], new: &[u32], weight: u32) {
        assert!(weight <= FULL_WEIGHT && old.len() == new.len() && old.len() <= self.0.len / 4);

        let dst = self.0.base as *mut u32;
        let mut processed = 0;

        if std::is_x86_feature_detected!("avx2") {
            let chunks = old.as_chunks::<8>().0;

            // SAFETY: AVX2 is present; equal-length inputs and size seals cover all stores.
            unsafe { fade_avx2(dst, chunks, new.as_chunks().0, weight) };
            processed = chunks.len() * 8;
        }

        // Scalar tail for the last pixels that do not fill a group of eight.
        let tail = old[processed..].iter().zip(&new[processed..]);

        for (i, (&old_pixel, &new_pixel)) in tail.enumerate() {
            // SAFETY: page-aligned mapping, checked extent, no destination references.
            unsafe {
                dst.add(processed + i)
                    .write(mix_opaque(old_pixel, new_pixel, weight))
            };
        }
    }
}

/// Mix two XRGB pixels by `weight` out of 256 toward `new`; the result is opaque.
fn mix_opaque(old: u32, new: u32, weight: u32) -> u32 {
    let old_weight = FULL_WEIGHT - weight;
    let red_blue = ((old & RED_BLUE) * old_weight + (new & RED_BLUE) * weight) >> 8 & RED_BLUE;
    let green = ((old & GREEN) * old_weight + (new & GREEN) * weight) >> 8 & GREEN;

    OPAQUE_ALPHA | red_blue | green
}

/// Fade eight pixels per iteration into `dst`; same arithmetic as [`mix_opaque`].
///
/// # Safety
///
/// The CPU must support AVX2, and `dst` must be valid for writing
/// `old.len() * 8` pixels. `new` must be at least as long as `old`.
#[target_feature(enable = "avx2")]
unsafe fn fade_avx2(dst: *mut u32, old: &[[u32; 8]], new: &[[u32; 8]], weight: u32) {
    let weight = _mm256_set1_epi16(weight as i16);
    let low_bytes = _mm256_set1_epi16(255);

    for (i, (old, new)) in old.iter().zip(new).enumerate() {
        // SAFETY: each input array covers 32 bytes. Caller guarantees all output
        // chunks fit inside the writable size-sealed mapping. The helper only
        // needs AVX2, which this function enables.
        unsafe {
            let old = _mm256_loadu_si256(old.as_ptr().cast());
            let new = _mm256_loadu_si256(new.as_ptr().cast());

            // Blue and red sit in the low byte of each 16-bit lane, green and
            // alpha in the high byte.
            let blue_red = lerp_lanes(
                _mm256_and_si256(old, low_bytes),
                _mm256_and_si256(new, low_bytes),
                weight,
            );
            let green_alpha = lerp_lanes(
                _mm256_srli_epi16::<8>(old),
                _mm256_srli_epi16::<8>(new),
                weight,
            );

            let out = _mm256_or_si256(
                _mm256_srli_epi16::<8>(blue_red),
                _mm256_andnot_si256(low_bytes, green_alpha),
            );
            _mm256_storeu_si256(dst.add(i * 8).cast(), out);
        }
    }
}

/// `old * 256 + (new - old) * weight` per 16-bit lane: the high byte holds the mixed channel.
///
/// # Safety
///
/// The CPU must support AVX2.
#[inline(always)]
unsafe fn lerp_lanes(old: __m256i, new: __m256i, weight: __m256i) -> __m256i {
    // SAFETY: the caller guarantees AVX2.
    unsafe {
        let delta = _mm256_mullo_epi16(_mm256_sub_epi16(new, old), weight);
        _mm256_add_epi16(_mm256_slli_epi16::<8>(old), delta)
    }
}
