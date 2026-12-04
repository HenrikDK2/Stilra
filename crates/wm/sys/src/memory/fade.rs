use super::OutputMemory;

impl OutputMemory {
    pub fn fade_stripes(&mut self, old: &[u32], new: &[u32], t: u32, width: usize) {
        assert!(t <= 256 && old.len() == new.len() && old.len() <= self.0.len / 4);
        let dst = self.0.base as *mut u32;
        for (y, (a, b)) in old.chunks(width).zip(new.chunks(width)).enumerate() {
            let color = blend(a[0], b[0], t);
            for x in 0..a.len() {
                // SAFETY: row and column index lies within the checked output extent.
                unsafe { dst.add(y * width + x).write(color) };
            }
        }
    }

    /// Interpolate opaque RGB pixels with an eight-bit fractional weight.
    pub fn fade(&mut self, old: &[u32], new: &[u32], t: u32) {
        assert!(t <= 256 && old.len() == new.len() && old.len() <= self.0.len / 4);
        let dst = self.0.base as *mut u32;
        let mut processed = 0;
        if std::is_x86_feature_detected!("avx2") {
            let chunks = old.as_chunks::<8>().0;
            // SAFETY: AVX2 is present; equal-length inputs and size seals cover all stores.
            unsafe { fade_eight(dst, chunks, new.as_chunks().0, t) };
            processed = chunks.len() * 8;
        }
        for (i, (&a, &b)) in old[processed..].iter().zip(&new[processed..]).enumerate() {
            // SAFETY: page-aligned mapping, checked extent, no destination references.
            unsafe { dst.add(processed + i).write(blend(a, b, t)) };
        }
    }
}

fn blend(a: u32, b: u32, t: u32) -> u32 {
    let rb = ((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8 & 0xff00ff;
    let g = ((a & 0xff00) * (256 - t) + (b & 0xff00) * t) >> 8 & 0xff00;
    0xff000000 | rb | g
}

#[target_feature(enable = "avx2")]
unsafe fn fade_eight(dst: *mut u32, old: &[[u32; 8]], new: &[[u32; 8]], t: u32) {
    use core::arch::x86_64::*;
    let t = _mm256_set1_epi16(t as i16);
    let mix = |a, b| {
        let delta = _mm256_mullo_epi16(_mm256_sub_epi16(b, a), t);
        _mm256_add_epi16(_mm256_slli_epi16::<8>(a), delta)
    };
    let mask = _mm256_set1_epi16(255);
    for (i, (old, new)) in old.iter().zip(new).enumerate() {
        // SAFETY: each input array covers 32 bytes. Caller guarantees all output
        // chunks fit inside the writable size-sealed mapping.
        unsafe {
            let a = _mm256_loadu_si256(old.as_ptr().cast());
            let b = _mm256_loadu_si256(new.as_ptr().cast());
            let rb = mix(_mm256_and_si256(a, mask), _mm256_and_si256(b, mask));
            let ga = mix(_mm256_srli_epi16::<8>(a), _mm256_srli_epi16::<8>(b));
            let out = _mm256_or_si256(_mm256_srli_epi16::<8>(rb), _mm256_andnot_si256(mask, ga));
            _mm256_storeu_si256(dst.add(i * 8).cast(), out);
        }
    }
}
