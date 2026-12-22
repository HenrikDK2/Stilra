//! Process-local fingerprints for detecting changes in large pixel buffers.

use std::arch::x86_64::*;

/// Appends one nonzero fingerprint per visible row, ignoring stride padding.
/// Returns false without touching the output when the caller should fall back
/// to its portable hash. The choice is stable for the life of the process.
pub fn append(image: &[u8], stride: usize, width: usize, hashes: &mut Vec<u64>) -> bool {
    append_wide_batch(image, stride, width, hashes, false)
}

/// Like [`append`], keeping the 4-way interleaved VAES kernel active for batches
/// of a large full image (`prefer_interleave`) so incremental early-exit checks do
/// not lose wide interleaving on steady-state frames.
pub fn append_wide_batch(
    image: &[u8],
    stride: usize,
    width: usize,
    hashes: &mut Vec<u64>,
    prefer_interleave: bool,
) -> bool {
    if width < 64
        || stride < width
        || image.len() % stride != width % stride
        || !is_x86_feature_detected!("aes")
    {
        return false;
    }

    if is_x86_feature_detected!("vaes") && is_x86_feature_detected!("avx2") {
        // SAFETY: the checks above cover AES, VAES and AVX2.
        unsafe { append_wide(image, stride, width, hashes, prefer_interleave) }
    } else {
        // SAFETY: AES was checked above. SSE2 is baseline on x86-64.
        unsafe { append_aes(image, stride, width, hashes) }
    }
    true
}

#[target_feature(enable = "aes,vaes,avx2")]
fn append_wide(
    image: &[u8],
    stride: usize,
    width: usize,
    hashes: &mut Vec<u64>,
    prefer_interleave: bool,
) {
    // Keep the single-stream kernel for narrow or small images and any
    // incomplete group left after interleaving large images.
    const MIN_BYTES: usize = 16 * 1024 * 1024;
    const MIN_WIDTH: usize = 16 * 1024;
    let image = if width >= MIN_WIDTH
        && (prefer_interleave
            || (image.len() >= MIN_BYTES && image.chunks(stride).len() * width >= MIN_BYTES))
    {
        interleave(image, stride, width, hashes)
    } else {
        image
    };
    // VAES processes two independent 128-bit chains per register. Keep the
    // same seed and byte order as append_aes, with lane 1 in the low half.
    let first_seed = _mm256_set_epi64x(width as i64, 2, width as i64, 1);
    let second_seed = _mm256_set_epi64x(width as i64, 4, width as i64, 3);
    for row in image.chunks(stride) {
        let (blocks, tail) = row[..width].as_chunks::<64>();
        let (mut first, mut second) = (first_seed, second_seed);
        for block in blocks {
            let (left, right) = block.split_at(32);
            // SAFETY: both halves contain exactly 32 readable bytes.
            unsafe {
                first = _mm256_aesenc_epi128(first, _mm256_loadu_si256(left.as_ptr().cast()));
                second = _mm256_aesenc_epi128(second, _mm256_loadu_si256(right.as_ptr().cast()));
            }
        }
        hashes.push(finish_wide(width, first, second, tail));
    }
}

#[inline(never)]
#[target_feature(enable = "aes,vaes,avx2")]
fn interleave<'a>(image: &'a [u8], stride: usize, width: usize, hashes: &mut Vec<u64>) -> &'a [u8] {
    let mut rows = image.chunks(stride);
    let groups = rows.len() / 4;
    for _ in 0..groups {
        let group = std::array::from_fn(|_| rows.next().expect("four rows are left"));
        hash_four(group, width, hashes);
    }
    if rows.len() == 0 {
        &[]
    } else {
        &image[groups * 4 * stride..]
    }
}

// PERF: P-row-hash-ptr — single offset induction variable over 4 row pointers avoids
// 4 slice-iterator pairs and per-block unwrap branches inside the VAES inner loop.
#[inline]
#[target_feature(enable = "aes,vaes,avx2")]
fn hash_four(rows: [&[u8]; 4], width: usize, hashes: &mut Vec<u64>) {
    assert!(rows.iter().all(|row| row.len() >= width));
    let mut first = [_mm256_set_epi64x(width as i64, 2, width as i64, 1); 4];
    let mut second = [_mm256_set_epi64x(width as i64, 4, width as i64, 3); 4];
    let body_bytes = (width / 64) * 64;
    let ptrs = rows.map(<[u8]>::as_ptr);
    let mut offset = 0usize;
    while offset < body_bytes {
        for i in 0..4 {
            // SAFETY: asserted `rows[i].len() >= width >= body_bytes`, so
            // `offset..offset + 64` is readable for every row.
            unsafe {
                let ptr = ptrs[i].add(offset);
                first[i] = _mm256_aesenc_epi128(first[i], _mm256_loadu_si256(ptr.cast()));
                second[i] = _mm256_aesenc_epi128(second[i], _mm256_loadu_si256(ptr.add(32).cast()));
            }
        }
        offset += 64;
    }
    for i in 0..4 {
        hashes.push(finish_wide(
            width,
            first[i],
            second[i],
            &rows[i][body_bytes..width],
        ));
    }
}

#[inline]
#[target_feature(enable = "aes,vaes,avx2")]
fn finish_wide(width: usize, mut first: __m256i, mut second: __m256i, tail: &[u8]) -> u64 {
    if !tail.len().is_multiple_of(4) {
        return finish(width, split_wide(first, second), tail);
    }
    if !tail.is_empty() {
        // Pixel rows end on a four-byte boundary. Masked loads supply the
        // original zero padding without clearing/copying a stack buffer.
        let words = _mm256_set1_epi32((tail.len() / 4) as i32);
        let left = _mm256_cmpgt_epi32(words, _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7));
        let right = _mm256_cmpgt_epi32(words, _mm256_setr_epi32(8, 9, 10, 11, 12, 13, 14, 15));
        // SAFETY: enabled mask lanes each cover four tail bytes; masked-off
        // lanes do not read memory. The second pointer is used only when present.
        unsafe {
            let pixels = _mm256_maskload_epi32(tail.as_ptr().cast(), left);
            first = _mm256_aesenc_epi128(first, pixels);
            let pixels = if tail.len() > 32 {
                _mm256_maskload_epi32(tail.as_ptr().add(32).cast(), right)
            } else {
                _mm256_setzero_si256()
            };
            second = _mm256_aesenc_epi128(second, pixels);
        }
    }
    let seed = _mm_set_epi64x(width as i64, 1);
    let pair = _mm256_broadcastsi128_si256(seed);
    // Keep the four independent finalization chains in two vector registers.
    first = _mm256_aesenc_epi128(_mm256_aesenc_epi128(first, pair), pair);
    second = _mm256_aesenc_epi128(_mm256_aesenc_epi128(second, pair), pair);
    reduce(seed, split_wide(first, second))
}

#[inline]
#[target_feature(enable = "avx2")]
fn split_wide(first: __m256i, second: __m256i) -> [__m128i; 4] {
    [
        _mm256_castsi256_si128(first),
        _mm256_extracti128_si256::<1>(first),
        _mm256_castsi256_si128(second),
        _mm256_extracti128_si256::<1>(second),
    ]
}

#[target_feature(enable = "aes")]
fn append_aes(image: &[u8], stride: usize, width: usize, hashes: &mut Vec<u64>) {
    let seeds = [1, 2, 3, 4].map(|lane| _mm_set_epi64x(width as i64, lane));
    for row in image.chunks(stride) {
        let (blocks, tail) = row[..width].as_chunks::<64>();
        let mut lanes = seeds;

        // Four independent chains hide round latency. Feed every byte into
        // an ordered chain, including repeated runs of solid pixels.
        for block in blocks {
            mix_block(&mut lanes, block);
        }
        hashes.push(finish(width, lanes, tail));
    }
}

#[inline]
#[target_feature(enable = "aes")]
fn mix_block(lanes: &mut [__m128i; 4], block: &[u8; 64]) {
    let (chunks, _) = block.as_chunks::<16>();
    for (i, lane) in lanes.iter_mut().enumerate() {
        // SAFETY: each chunk contains exactly 16 readable bytes.
        let pixels = unsafe { _mm_loadu_si128(chunks[i].as_ptr().cast()) };
        *lane = _mm_aesenc_si128(*lane, pixels);
    }
}

#[inline]
#[target_feature(enable = "aes")]
fn finish(width: usize, mut lanes: [__m128i; 4], tail: &[u8]) -> u64 {
    let seed = _mm_set_epi64x(width as i64, 1);
    // Never feed pixels twice: overlapping the last block can cancel a
    // change when adjacent lanes are folded together.
    if !tail.is_empty() {
        let mut padded = [0; 64];
        padded[..tail.len()].copy_from_slice(tail);
        mix_block(&mut lanes, &padded);
    }

    // Mix each lane before reduction so a repeated pixel change in
    // several lanes cannot cancel directly at the final round key.
    for lane in &mut lanes {
        *lane = _mm_aesenc_si128(_mm_aesenc_si128(*lane, seed), seed);
    }
    reduce(seed, lanes)
}

#[inline]
#[target_feature(enable = "aes")]
fn reduce(seed: __m128i, lanes: [__m128i; 4]) -> u64 {
    let left = _mm_aesenc_si128(lanes[0], lanes[1]);
    let right = _mm_aesenc_si128(lanes[2], lanes[3]);
    let mut mixed = _mm_aesenc_si128(left, right);
    // Diffuse the final input through both halves before truncating.
    for _ in 0..4 {
        mixed = _mm_aesenc_si128(mixed, seed);
    }
    (_mm_cvtsi128_si64(mixed) as u64).max(1)
}

#[cfg(test)]
mod tests;
