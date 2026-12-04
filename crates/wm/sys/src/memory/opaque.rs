//! Rectangle copies for opaque surfaces.

use std::arch::x86_64::*;

/// Copies at least this many bytes bypass the cache with streaming stores.
const STREAMING_MIN_BYTES: usize = 1024 * 1024;

/// Bytes per cache line, and per streamed block of two AVX2 stores.
const CACHE_LINE: usize = 64;

/// Stream large opaque rectangles without fetching destination cache lines.
///
/// Copies `rows` rows of `width` bytes; panics when a rectangle exceeds its slice.
pub fn copy_opaque(
    dst: &mut [u8],
    dst_stride: usize,
    src: &[u8],
    src_stride: usize,
    width: usize,
    rows: usize,
) {
    if rows == 0 || width == 0 {
        return;
    }

    for (len, stride) in [(src.len(), src_stride), (dst.len(), dst_stride)] {
        assert!(width <= stride && width <= len && rows - 1 <= (len - width) / stride);
    }

    let source_rows = src.chunks(src_stride).take(rows);
    let target_rows = dst.chunks_mut(dst_stride).take(rows);

    if width * rows >= STREAMING_MIN_BYTES && std::is_x86_feature_detected!("avx2") {
        for (source_row, target_row) in source_rows.zip(target_rows) {
            // SAFETY: runtime detection establishes AVX2 support; slices cover the row.
            unsafe { stream_row(&mut target_row[..width], &source_row[..width]) };
        }

        // SAFETY: x86-64 supports SSE2. Complete streaming stores before reuse.
        unsafe { _mm_sfence() };
    } else {
        for (source_row, target_row) in source_rows.zip(target_rows) {
            target_row[..width].copy_from_slice(&source_row[..width]);
        }
    }
}

/// Copy one row, streaming every cache-line-aligned destination block.
///
/// # Safety
///
/// The CPU must support AVX2. Panics unless `dst` and `src` have equal lengths.
#[target_feature(enable = "avx2")]
unsafe fn stream_row(dst: &mut [u8], src: &[u8]) {
    // Plain copy up to the first cache line boundary of the destination.
    let head = dst.as_ptr().align_offset(CACHE_LINE).min(dst.len());
    dst[..head].copy_from_slice(&src[..head]);

    let (target_blocks, target_tail) = dst[head..].as_chunks_mut::<CACHE_LINE>();
    let (source_blocks, source_tail) = src[head..].as_chunks::<CACHE_LINE>();

    for (target, source) in target_blocks.iter_mut().zip(source_blocks) {
        // SAFETY: each block spans 64 bytes; both target stores are 32-byte aligned.
        unsafe {
            let from = source.as_ptr().cast::<__m256i>();
            let to = target.as_mut_ptr().cast::<__m256i>();
            _mm256_stream_si256(to, _mm256_loadu_si256(from));
            _mm256_stream_si256(to.add(1), _mm256_loadu_si256(from.add(1)));
        }
    }

    target_tail.copy_from_slice(source_tail);
}
