/// Stream large opaque rectangles without fetching destination cache lines.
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
    let source = src.chunks(src_stride).take(rows);
    let target = dst.chunks_mut(dst_stride).take(rows);
    if width * rows >= 1024 * 1024 && std::is_x86_feature_detected!("avx2") {
        for (src, dst) in source.zip(target) {
            // SAFETY: runtime detection establishes AVX2 support; slices cover the row.
            unsafe { stream_row(&mut dst[..width], &src[..width]) };
        }
        // SAFETY: x86-64 supports SSE2. Complete streaming stores before reuse.
        unsafe { std::arch::x86_64::_mm_sfence() };
    } else {
        for (src, dst) in source.zip(target) {
            dst[..width].copy_from_slice(&src[..width]);
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn stream_row(dst: &mut [u8], src: &[u8]) {
    use std::arch::x86_64::*;
    let head = dst.as_ptr().align_offset(64).min(dst.len());
    dst[..head].copy_from_slice(&src[..head]);
    let (blocks, tail) = dst[head..].as_chunks_mut::<64>();
    let (sources, rest) = src[head..].as_chunks::<64>();
    for (d, s) in blocks.iter_mut().zip(sources) {
        // SAFETY: each block spans 64 bytes; both target stores are 32-byte aligned.
        unsafe {
            let from = s.as_ptr().cast::<__m256i>();
            let to = d.as_mut_ptr().cast::<__m256i>();
            _mm256_stream_si256(to, _mm256_loadu_si256(from));
            _mm256_stream_si256(to.add(1), _mm256_loadu_si256(from.add(1)));
        }
    }
    tail.copy_from_slice(rest);
}
