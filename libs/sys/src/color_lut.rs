//! Packed output rows using the same trilinear interpolation on RGB lanes.
use core::arch::x86_64::*;

#[derive(Clone, Copy)]
struct Coordinate {
    vertex: usize,
    fraction: f32,
}

/// A sampled RGB correction and the code coordinates used by the row kernels.
pub struct Grid {
    vertices: Vec<[f32; 4]>,
    axes: [Vec<Coordinate>; 3],
    side: usize,
}

impl Grid {
    /// Cube dimensions and RGBA32F texels for the shader's 2D cube layout.
    pub(crate) fn texels(&self) -> (u32, &[u8]) {
        let vertices = self.vertices.as_flattened();

        // SAFETY: the initialized f32 lanes have no padding, and the byte slice
        // borrows the same allocation for the same lifetime.
        let bytes = unsafe {
            std::slice::from_raw_parts(vertices.as_ptr().cast(), std::mem::size_of_val(vertices))
        };

        (self.side as u32, bytes)
    }

    /// Builds a cube from blue-major RGB nodes and one transfer lookup per axis.
    pub fn new(side: usize, nodes: &[[f32; 3]], signals: &[f32]) -> Self {
        assert!(side >= 2 && side.checked_pow(3) == Some(nodes.len()));
        assert!(matches!(signals.len(), 256 | 1024));

        Self {
            vertices: nodes.iter().map(|&[r, g, b]| [r, g, b, 0.]).collect(),
            axes: [side * side, side, 1].map(|stride| {
                signals
                    .iter()
                    .map(|&signal| {
                        let position = signal.clamp(0., 1.) * (side - 1) as f32;
                        let lower = (position as usize).min(side - 2);

                        Coordinate {
                            vertex: lower * stride,
                            fraction: position - lower as f32,
                        }
                    })
                    .collect()
            }),
            side,
        }
    }

    /// Maps opaque SDR rows, including their linear-light calibration.
    pub fn sdr(&self, source: &[u8], target: &mut [u8], matrix: &SdrMatrix) {
        assert_eq!(self.axes[0].len(), 256);
        assert_eq!(source.len(), target.len());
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
                let rgb = self.sample(codes).map(|value| (value * 255. + 0.5) as u8);
                result = [rgb[2], rgb[1], rgb[0], 255];
            }

            *dst = result;
        }
    }

    /// Corrects PQ words in place, keeping the top two packed bits.
    pub fn pq(&self, pixels: &mut [u32], encode: &[u16; 16384]) {
        assert_eq!(self.axes[0].len(), 1024);
        let mut previous = u32::MAX;
        let mut corrected = 0;

        for word in pixels {
            let key = *word & 0x3fff_ffff;

            if previous != key {
                previous = key;
                let input = [20, 10, 0].map(|shift| (key >> shift) as usize & 1023);
                let [red, green, blue] = self.sample(input).map(|value| {
                    let index = (value * 16383. + 0.5) as usize;
                    u32::from(encode[index.min(16383)])
                });
                corrected = red << 20 | green << 10 | blue;
            }

            *word = (*word & 0xc000_0000) | corrected;
        }
    }

    #[inline]
    fn sample(&self, [red, green, blue]: [usize; 3]) -> [f32; 3] {
        // SAFETY: callers derive indices from 8- or 10-bit fields and verify
        // that the grid has the corresponding number of code coordinates.
        // SSE is required by the x86-64 ABI.
        unsafe {
            let red = *self.axes[0].get_unchecked(red);
            let green = *self.axes[1].get_unchecked(green);
            let blue = *self.axes[2].get_unchecked(blue);
            let base = red.vertex + green.vertex + blue.vertex;
            let plane = self.side * self.side;
            let load = |i: usize| _mm_loadu_ps(self.vertices.get_unchecked(i).as_ptr());
            let b = _mm_set1_ps(blue.fraction);
            let g = _mm_set1_ps(green.fraction);
            let r = _mm_set1_ps(red.fraction);
            let along_blue = |i| lerp(load(i), load(i + 1), b);
            let along_green = |i| lerp(along_blue(i), along_blue(i + self.side), g);
            let value = lerp(along_green(base), along_green(base + plane), r);
            let mut rgb = [0.; 4];
            _mm_storeu_ps(rgb.as_mut_ptr(), value);
            [rgb[0], rgb[1], rgb[2]]
        }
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
    encode: Vec<(u16, u8)>,
    weights: [f32; 3],
    peak: f32,
}

const CODE_SHIFT: u32 = 15;
const CODE_BASE: u32 = (127 - 32) << (23 - CODE_SHIFT);
const BIN_SIZE: u32 = 1 << CODE_SHIFT;

impl SdrMatrix {
    /// Retains the exact quantization threshold in each floating-point bin.
    pub fn new(
        matrix: [[f32; 3]; 3],
        source_white: f32,
        peak: f32,
        weights: [f32; 3],
        code: impl Fn(f32) -> u8,
    ) -> Self {
        let decode: [f32; 256] =
            std::array::from_fn(|code| (code as f32 / 255.).powf(2.2) * source_white);
        let contributions = Box::new(std::array::from_fn(|axis| {
            decode.map(|light| {
                let [r, g, b] = matrix.map(|row| row[axis] * light);
                [r, g, b, 0.]
            })
        }));
        let encode = (CODE_BASE..=peak.to_bits() >> CODE_SHIFT)
            .map(|bin| {
                let start = bin << CODE_SHIFT;
                let low = code(f32::from_bits(start));
                let next = code(f32::from_bits(start + BIN_SIZE - 1));
                let mut left = 0;
                let mut right = BIN_SIZE;

                if next != low {
                    debug_assert_eq!(next - low, 1);

                    while left < right {
                        let mid = (left + right) / 2;

                        if code(f32::from_bits(start + mid)) == low {
                            left = mid + 1;
                        } else {
                            right = mid;
                        }
                    }
                }

                (right as u16, low)
            })
            .collect();

        Self {
            contributions,
            encode,
            weights,
            peak,
        }
    }

    #[inline]
    fn codes(&self, [r, g, b]: [usize; 3]) -> [usize; 3] {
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

            light = light.map(|value| (neutral + scale * (value - neutral)).clamp(0., self.peak));
        }

        [light[0], light[1], light[2]].map(|value| {
            let bits = value.to_bits() & 0x7fff_ffff;
            let bin = bits >> CODE_SHIFT;

            if bin < CODE_BASE {
                return 0;
            }

            let (threshold, low) = self.encode[(bin - CODE_BASE) as usize];
            usize::from(low) + usize::from((bits & (BIN_SIZE - 1)) >= u32::from(threshold))
        })
    }
}
