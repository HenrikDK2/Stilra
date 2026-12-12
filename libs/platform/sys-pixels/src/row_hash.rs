//! Process-local fingerprints for detecting changes in large pixel buffers.

use std::arch::x86_64::*;

/// Appends one nonzero fingerprint per visible row, ignoring stride padding.
/// Returns false without touching the output when the caller should fall back
/// to its portable hash. The choice is stable for the life of the process.
pub fn append(image: &[u8], stride: usize, width: usize, hashes: &mut Vec<u64>) -> bool {
    if width < 64
        || stride < width
        || image.len() % stride != width % stride
        || !is_x86_feature_detected!("aes")
    {
        return false;
    }

    // SAFETY: AES support was checked above. SSE2 is baseline on x86-64.
    unsafe { append_aes(image, stride, width, hashes) }
    true
}

#[target_feature(enable = "aes")]
unsafe fn append_aes(image: &[u8], stride: usize, width: usize, hashes: &mut Vec<u64>) {
    for row in image.chunks(stride) {
        let row = &row[..width];
        let (blocks, tail) = row.as_chunks::<64>();
        let seed = _mm_set_epi64x(width as i64, 1);
        let mut lanes = [1, 2, 3, 4].map(|lane| _mm_set_epi64x(width as i64, lane));

        // Four independent chains hide round latency. Feed every byte into
        // an ordered chain, including repeated runs of solid pixels.
        for block in blocks {
            for (lane, bytes) in lanes.iter_mut().zip(block.as_chunks::<16>().0) {
                // SAFETY: each chunk contains exactly 16 readable bytes.
                let pixels = unsafe { _mm_loadu_si128(bytes.as_ptr().cast()) };
                *lane = _mm_aesenc_si128(*lane, pixels);
            }
        }

        // Never feed pixels twice: overlapping the last block can cancel a
        // change when adjacent lanes are folded together.
        if !tail.is_empty() {
            let mut padded = [0; 64];
            padded[..tail.len()].copy_from_slice(tail);
            for (lane, bytes) in lanes.iter_mut().zip(padded.as_chunks::<16>().0) {
                // SAFETY: each chunk contains exactly 16 readable bytes.
                let pixels = unsafe { _mm_loadu_si128(bytes.as_ptr().cast()) };
                *lane = _mm_aesenc_si128(*lane, pixels);
            }
        }

        // Mix each lane before reduction so a repeated pixel change in
        // several lanes cannot cancel directly at the final round key.
        for lane in &mut lanes {
            *lane = _mm_aesenc_si128(_mm_aesenc_si128(*lane, seed), seed);
        }
        let left = _mm_aesenc_si128(lanes[0], lanes[1]);
        let right = _mm_aesenc_si128(lanes[2], lanes[3]);
        let mut mixed = _mm_aesenc_si128(left, right);
        // Diffuse the final input through both halves before truncating.
        for _ in 0..4 {
            mixed = _mm_aesenc_si128(mixed, seed);
        }
        hashes.push((_mm_cvtsi128_si64(mixed) as u64).max(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_leaves_the_row_table_untouched() {
        let mut hashes = vec![42];
        assert!(!append(&[0; 32], 32, 32, &mut hashes));
        assert!(!append(&[0; 127], 64, 64, &mut hashes));
        assert_eq!(hashes, [42]);
    }

    #[test]
    fn every_byte_affects_the_fingerprint_including_partial_blocks() {
        if !is_x86_feature_detected!("aes") {
            return;
        }

        for width in (64..=192).step_by(4) {
            let mut row = vec![0; width];
            let mut hashes = Vec::new();
            assert!(append(&row, width, width, &mut hashes));
            assert_ne!(hashes[0], 0);

            for byte in 0..width {
                row[byte] = 1;
                assert!(append(&row, width, width, &mut hashes));
                row[byte] = 0;
            }

            hashes.sort_unstable();
            hashes.dedup();
            assert_eq!(hashes.len(), width + 1, "row width {width}");
        }
    }
}
