//! Packed output rows using the same trilinear interpolation on RGB lanes.
use core::arch::x86_64::*;

/// Packed vertices and coordinates for the SIMD row kernels.
pub struct Grid {
    vertices: Vec<[f32; 4]>,
    axis: Vec<(usize, f32)>,
    side: usize,
    /// SDR samples after blue interpolation, indexed by blue code then red and green.
    blue_samples: Vec<[f32; 4]>,
}

impl Grid {
    /// Cube dimensions and RGBA32F texels.
    pub fn texels(&self) -> (u32, &[[f32; 4]]) {
        (self.side as u32, &self.vertices)
    }

    /// Prepares grid coordinates for each input code.
    pub fn new(side: usize, vertices: Vec<[f32; 4]>, signals: &[f32]) -> Self {
        assert!(side >= 2 && side.checked_pow(3) == Some(vertices.len()));
        assert!(matches!(signals.len(), 256 | 1024));
        let axis = signals
            .iter()
            .map(|&signal| {
                let position = signal.clamp(0., 1.) * (side - 1) as f32;
                let lower = (position as usize).min(side - 2);
                (lower, position - lower as f32)
            })
            .collect::<Vec<_>>();

        let mut blue_samples = Vec::new();

        if signals.len() == 256 {
            blue_samples.reserve_exact(256 * side * side);

            for &(offset, fraction) in &axis {
                for row in vertices.chunks_exact(side) {
                    // SAFETY: SSE is required by the x86-64 ABI. Each load and
                    // store covers one complete RGBA vertex.
                    unsafe {
                        let low = _mm_loadu_ps(row[offset].as_ptr());
                        let high = _mm_loadu_ps(row[offset + 1].as_ptr());
                        let mut sample = [0.; 4];
                        _mm_storeu_ps(sample.as_mut_ptr(), lerp(low, high, _mm_set1_ps(fraction)));
                        blue_samples.push(sample);
                    }
                }
            }
        }

        Self {
            vertices,
            axis,
            side,
            blue_samples,
        }
    }

    /// Maps opaque SDR rows, including their linear-light calibration.
    pub fn sdr(&self, source: &[u8], target: &mut [u8], matrix: &SdrMatrix) {
        assert_eq!(self.axis.len(), 256);
        assert_eq!(source.len(), target.len());
        assert!(source.len().is_multiple_of(4));
        let mut previous = u32::MAX;
        let mut result = [0; 4];

        for (src, dst) in source
            .as_chunks::<4>()
            .0
            .iter()
            .zip(target.as_chunks_mut::<4>().0)
        {
            let key = u32::from_le_bytes(*src) & 0x00ff_ffff;

            if key != previous {
                previous = key;
                let [b, g, r, _] = *src;
                let codes = matrix.codes([r as usize, g as usize, b as usize]);
                // SAFETY: SSE2 is required by the x86-64 ABI.
                result = unsafe {
                    let codes = quantize::<255>(self.sample_sdr(codes));
                    let bgr = _mm_shuffle_epi32::<0xc6>(codes);
                    let words = _mm_packs_epi32(bgr, bgr);
                    let bytes = _mm_packus_epi16(words, words);
                    (_mm_cvtsi128_si32(bytes) as u32 | 0xff00_0000).to_le_bytes()
                };
            }

            *dst = result;
        }
    }

    /// Corrects PQ words in place, keeping the top two packed bits.
    pub fn pq(&self, pixels: &mut [u32], encode: &[u16; 16384]) {
        assert_eq!(self.axis.len(), 1024);
        let mut previous = u32::MAX;
        let mut corrected = 0;

        for word in pixels {
            let key = *word & 0x3fff_ffff;

            if previous != key {
                previous = key;
                let input = [20, 10, 0].map(|shift| (key >> shift) as usize & 1023);
                let mut indices = [0; 4];

                // SAFETY: the unaligned store covers the four i32 elements.
                // SSE2 is required by the x86-64 ABI.
                unsafe {
                    _mm_storeu_si128(
                        indices.as_mut_ptr().cast(),
                        quantize::<16383>(self.sample(input)),
                    );
                }

                let [red, green, blue, _] = indices.map(|index| u32::from(encode[index as usize]));
                corrected = red << 20 | green << 10 | blue;
            }

            *word = (*word & 0xc000_0000) | corrected;
        }
    }

    #[inline]
    fn sample_sdr(&self, [red, green, blue]: [u8; 3]) -> __m128 {
        // SAFETY: SDR callers pass 8-bit codes. The table stores one complete
        // red-green plane for each blue code. Grid construction bounds the
        // coordinate offsets so the four neighboring vertices fit.
        unsafe {
            let (r_base, r) = *self.axis.get_unchecked(usize::from(red));
            let (g_base, g) = *self.axis.get_unchecked(usize::from(green));
            let base = (usize::from(blue) * self.side + r_base) * self.side + g_base;
            let load = |i: usize| _mm_loadu_ps(self.blue_samples.get_unchecked(i).as_ptr());
            let g = _mm_set1_ps(g);
            let along_green = |i| lerp(load(i), load(i + 1), g);
            lerp(
                along_green(base),
                along_green(base + self.side),
                _mm_set1_ps(r),
            )
        }
    }

    #[inline]
    fn sample(&self, [red, green, blue]: [usize; 3]) -> __m128 {
        // SAFETY: callers derive indices from 8- or 10-bit fields and verify
        // that the grid has the corresponding number of code coordinates. Grid
        // construction bounds each offset so the eight neighboring vertices fit.
        // SSE is required by the x86-64 ABI.
        unsafe {
            let (r_base, r) = *self.axis.get_unchecked(red);
            let (g_base, g) = *self.axis.get_unchecked(green);
            let (b_base, b) = *self.axis.get_unchecked(blue);
            let base = (r_base * self.side + g_base) * self.side + b_base;
            let plane = self.side * self.side;
            let load = |i: usize| _mm_loadu_ps(self.vertices.get_unchecked(i).as_ptr());
            let b = _mm_set1_ps(b);
            let g = _mm_set1_ps(g);
            let r = _mm_set1_ps(r);
            let along_blue = |i| lerp(load(i), load(i + 1), b);
            let along_green = |i| lerp(along_blue(i), along_blue(i + self.side), g);
            lerp(along_green(base), along_green(base + plane), r)
        }
    }
}

#[inline]
fn quantize<const MAX: u16>(value: __m128) -> __m128i {
    // SAFETY: SSE2 is required by the x86-64 ABI.
    unsafe {
        let upper = _mm_set1_ps(f32::from(MAX));
        let rounded = _mm_add_ps(_mm_mul_ps(value, upper), _mm_set1_ps(0.5));
        let nonnegative = _mm_max_ps(rounded, _mm_setzero_ps());
        _mm_cvttps_epi32(_mm_min_ps(nonnegative, upper))
    }
}

#[inline]
fn lerp(low: __m128, high: __m128, fraction: __m128) -> __m128 {
    // SAFETY: SSE is required by the x86-64 ABI.
    unsafe { _mm_add_ps(low, _mm_mul_ps(_mm_sub_ps(high, low), fraction)) }
}

/// Lookup tables for an SDR matrix and gamma encoding.
pub struct SdrMatrix {
    contributions: Box<[[[f32; 4]; 256]; 3]>,
    encode: Vec<u32>,
    weights: [f32; 3],
    peak: f32,
}

impl SdrMatrix {
    /// Number of low float bits used to locate the transition within a bin.
    pub const CODE_SHIFT: u32 = 15;
    /// First bin stored in the SDR code table, including the zero sentinel.
    pub const CODE_BASE: u32 = ((127 - 32) << (23 - Self::CODE_SHIFT)) - 1;

    /// Prepares the SIMD kernel with precomputed contributions and code thresholds.
    pub fn new(
        contributions: Box<[[[f32; 4]; 256]; 3]>,
        encode: Vec<u32>,
        weights: [f32; 3],
        peak: f32,
    ) -> Self {
        Self {
            contributions,
            encode,
            weights,
            peak,
        }
    }

    #[inline]
    fn codes(&self, [r, g, b]: [usize; 3]) -> [u8; 3] {
        // SAFETY: all indices are 8-bit channel codes. Each load and store is
        // within one four-float array. SSE is required by the x86-64 ABI.
        let (mut light, outside) = unsafe {
            let r = _mm_loadu_ps(self.contributions[0].get_unchecked(r).as_ptr());
            let g = _mm_loadu_ps(self.contributions[1].get_unchecked(g).as_ptr());
            let b = _mm_loadu_ps(self.contributions[2].get_unchecked(b).as_ptr());
            let mut light = [0.; 4];
            let rgb = _mm_add_ps(_mm_add_ps(r, g), b);
            _mm_storeu_ps(light.as_mut_ptr(), rgb);
            let outside = _mm_or_ps(
                _mm_cmplt_ps(rgb, _mm_setzero_ps()),
                _mm_cmpgt_ps(rgb, _mm_set1_ps(self.peak)),
            );
            (light, _mm_movemask_ps(outside) != 0)
        };

        if outside {
            light = self.compress(light);
        }

        [light[0], light[1], light[2]].map(|value| {
            let bits = value.to_bits() & 0x7fff_ffff;
            let bin = (bits >> Self::CODE_SHIFT).saturating_sub(Self::CODE_BASE);
            let carry_offset = self.encode[bin as usize];
            let mask = (1 << Self::CODE_SHIFT) - 1;
            ((carry_offset + (bits & mask)) >> Self::CODE_SHIFT) as u8
        })
    }

    #[cold]
    #[inline(never)]
    fn compress(&self, light: [f32; 4]) -> [f32; 4] {
        let [r, g, b] = self.weights;
        let luminance = r * light[0] + g * light[1] + b * light[2];
        let neutral = luminance.clamp(0., self.peak);
        let mut scale = 1_f32;

        for value in &light[..3] {
            if *value < 0. {
                scale = scale.min(neutral / (luminance - *value));
            } else if *value > self.peak {
                scale = scale.min((self.peak - neutral) / (*value - luminance));
            }
        }

        light.map(|value| (neutral + scale * (value - neutral)).clamp(0., self.peak))
    }
}
