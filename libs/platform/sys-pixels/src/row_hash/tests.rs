use super::*;

#[test]
fn fallback_leaves_the_row_table_untouched() {
    let mut hashes = vec![42];
    assert!(!append(&[0; 32], 32, 32, &mut hashes));
    assert!(!append(&[0; 64], 0, 64, &mut hashes));
    assert!(!append(&[0; 127], 64, 64, &mut hashes));
    assert_eq!(hashes, [42]);
}

#[test]
fn unaligned_strided_rows_match_packed_aes_for_every_tail() {
    if !is_x86_feature_detected!("aes") {
        return;
    }

    let widths = (64..128)
        .chain(256..320)
        .chain([1024, 2937, 2944, 5888].map(|pixels| pixels * 4));
    for width in widths {
        for height in 1..=9 {
            for padding in [0, 7] {
                let stride = width + padding;
                let bytes: Vec<_> = (0..1 + (height - 1) * stride + width)
                    .map(|i| (i * 7 % 251) as u8)
                    .collect();
                let image = &bytes[1..];
                let mut expected = vec![42];
                for row in image.chunks(stride) {
                    // SAFETY: AES was checked above. Each row covers width bytes.
                    unsafe { append_aes(&row[..width], width, width, &mut expected) };
                }

                let mut hashes = vec![42];
                assert!(append(image, stride, width, &mut hashes));
                assert_eq!(
                    hashes, expected,
                    "{width} bytes, {height} rows, {padding} padding"
                );
            }
        }
    }
}

#[test]
fn packed_rows_preserve_full_and_partial_block_hashes() {
    if !is_x86_feature_detected!("aes") {
        return;
    }

    // Reference values from the original four-chain AES kernel.
    let row: Vec<_> = (0..191).map(|i| (i * 7 % 251) as u8).collect();
    let mut hashes = Vec::new();
    for width in [64, 65, 191] {
        assert!(append(&row[..width], width, width, &mut hashes));
    }
    assert_eq!(
        hashes,
        [0x68c45481034f72d2, 0x40cd0eb79567a193, 0x866f7e3cfadb4832]
    );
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

#[test]
fn strided_rows_ignore_padding_and_keep_neighboring_rows_independent() {
    if !is_x86_feature_detected!("aes") {
        return;
    }

    let (width, stride, height) = (319, 327, 9);
    let mut image = vec![0; (height - 1) * stride + width];
    let mut expected = Vec::new();
    assert!(append(&image, stride, width, &mut expected));
    for index in 0..height {
        for byte in [0, 31, 32, 63, 64, 255, 256, width - 1] {
            image[index * stride + byte] = 1;
            let mut hashes = Vec::new();
            assert!(append(&image, stride, width, &mut hashes));
            for row in 0..height {
                assert_eq!(hashes[row] == expected[row], row != index);
            }
            image[index * stride + byte] = 0;
        }
        if index + 1 < height {
            image[index * stride + width..(index + 1) * stride].fill(0xff);
        }
    }
    let mut hashes = Vec::new();
    assert!(append(&image, stride, width, &mut hashes));
    assert_eq!(hashes, expected);
}

#[test]
fn tail_loads_stop_before_a_protected_page() {
    if !is_x86_feature_detected!("aes") {
        return;
    }

    let mapping = GuardPage::new();
    // SAFETY: the owner mapped two pages and made only the second inaccessible.
    let bytes = unsafe { std::slice::from_raw_parts(mapping.base.cast::<u8>(), mapping.page) };
    for width in 64..128 {
        for trim in 0..4 {
            let end = bytes.len() - trim;
            let row = &bytes[end - width..end];
            let mut hashes = Vec::new();
            assert!(append(row, width, width, &mut hashes));

            let copy = row.to_vec();
            let mut expected = Vec::new();
            // SAFETY: AES was checked above; the private copy holds the whole row.
            unsafe { append_aes(&copy, width, width, &mut expected) };
            assert_eq!(hashes, expected, "tail {}, trim {trim}", width % 64);
        }
    }
}

struct GuardPage {
    base: *mut std::ffi::c_void,
    page: usize,
}

unsafe extern "C" {
    fn getpagesize() -> i32;
    fn mmap(
        address: *mut std::ffi::c_void,
        len: usize,
        protection: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut std::ffi::c_void;
    fn mprotect(address: *mut std::ffi::c_void, len: usize, protection: i32) -> i32;
    fn munmap(address: *mut std::ffi::c_void, len: usize) -> i32;
}

impl GuardPage {
    fn new() -> Self {
        // SAFETY: getpagesize has no preconditions. mmap requests private,
        // anonymous read/write pages, without a fixed address or backing fd.
        let (page, base) = unsafe {
            let page = getpagesize() as usize;
            (page, mmap(std::ptr::null_mut(), page * 2, 3, 0x22, -1, 0))
        };
        assert_ne!(base as usize, usize::MAX);
        assert!(!base.is_null());
        let mapping = Self { base, page };
        // SAFETY: both pages belong to this mapping. Fill the readable page,
        // then remove every permission from the page immediately after it.
        unsafe {
            base.cast::<u8>().write_bytes(9, page);
            assert_eq!(mprotect(base.byte_add(page), page, 0), 0);
        }
        mapping
    }
}

impl Drop for GuardPage {
    fn drop(&mut self) {
        // SAFETY: this owner holds the original mapping and its exact length.
        assert_eq!(unsafe { munmap(self.base, self.page * 2) }, 0);
    }
}

#[test]
fn interleaved_rows_match_independent_aes_across_a_partial_group() {
    if !is_x86_feature_detected!("aes")
        || !is_x86_feature_detected!("vaes")
        || !is_x86_feature_detected!("avx2")
    {
        return;
    }
    let width = 17_520;
    let stride = width + 7;
    let height = 963;
    let mut storage = vec![0u8; 1 + (height - 1) * stride + width];
    let image = &mut storage[1..];
    for (index, row) in image.chunks_mut(stride).enumerate() {
        row[..width].fill(index as u8);
        row[width - 1] = (index >> 8) as u8;
        row[width..].fill(0xff);
    }
    let mut expected = vec![17];
    // SAFETY: AES was checked above. Each row has at least width readable bytes.
    unsafe { append_aes(image, stride, width, &mut expected) };
    let mut actual = vec![17];
    assert!(append(image, stride, width, &mut actual));
    assert_eq!(actual, expected);
}

#[test]
fn append_wide_batch_matches_append_on_wide_rows() {
    let width = 16 * 1024 + 64;
    let stride = width + 64;
    let rows = 8usize;
    let mut storage = vec![0u8; (rows - 1) * stride + width];
    for row in 0..rows {
        let slice = &mut storage[row * stride..row * stride + width];
        for (idx, byte) in slice.iter_mut().enumerate() {
            *byte = (idx.wrapping_mul(31) ^ row.wrapping_mul(17)) as u8;
        }
    }
    let mut normal = Vec::new();
    let mut batched = Vec::new();
    if !is_x86_feature_detected!("aes") {
        assert!(!append(&storage, stride, width, &mut normal));
        assert!(!append_wide_batch(
            &storage,
            stride,
            width,
            &mut batched,
            true
        ));
        assert!(normal.is_empty() && batched.is_empty());
        return;
    }
    assert!(append(&storage, stride, width, &mut normal));
    assert!(append_wide_batch(
        &storage,
        stride,
        width,
        &mut batched,
        true
    ));
    assert_eq!(batched, normal);
}
