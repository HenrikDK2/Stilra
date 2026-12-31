#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn flowing_frames_release_only_unused_upload_chunks() {
    let Ok(device) = crate::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut ring = UploadRing::new(&graphics).unwrap();
    let small = LARGE_CHUNK_STEP;
    let large = 2 * small;
    let reserve =
        // SAFETY: the reserved chunk is never moved.
        |ring: &mut UploadRing, size| unsafe { ring.reserve(&graphics, size, 4) }.unwrap().2;

    assert!(reserve(&mut ring, small));
    assert!(reserve(&mut ring, large));
    ring.rewind_at(0);

    // Skip the middle chunk, reusing the larger one just before expiry.
    assert!(!reserve(&mut ring, large));
    ring.rewind_at(SPARE_NS - 1);
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + small + large);
    ring.rewind_at(SPARE_NS);
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + small + large);
    assert!(!reserve(&mut ring, large - 4));
    // SAFETY: nothing was ever submitted.
    unsafe { ring.release_unused() };
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + large);

    // Removing the skipped chunk preserves the cursor in the active one.
    // SAFETY: the reserved chunk is never moved.
    let (_, offset, grew) = unsafe { ring.reserve(&graphics, 4, 4) }.unwrap();
    assert!(!grew);
    assert_eq!(offset, large - 4);
    ring.rewind_at(SPARE_NS + 1);
    assert!(!reserve(&mut ring, 4));
    ring.rewind_at(2 * SPARE_NS + 1);
    // SAFETY: nothing was ever submitted.
    unsafe { ring.release_unused() };
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES);
    assert!(!ring.has_transient_chunks());

    // Simultaneous expiry must not stack multiple frees in a single frame.
    assert!(reserve(&mut ring, small));
    assert!(reserve(&mut ring, large));
    ring.rewind_at(3 * SPARE_NS);
    ring.rewind_at(4 * SPARE_NS);
    // SAFETY: nothing was ever submitted.
    unsafe { ring.release_unused() };
    assert_eq!(ring.chunks.len(), 2);

    // A new write before presentation cancels expiry, even for a late flip.
    ring.rewind_at(4 * SPARE_NS + 1);
    assert!(!reserve(&mut ring, small));
    // SAFETY: nothing was ever submitted.
    unsafe { ring.release_unused() };
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + small);
}

#[test]
fn small_overflow_does_not_keep_oversized_chunk_alive() {
    let Ok(device) = crate::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut ring = UploadRing::new(&graphics).unwrap();
    let huge = 8 * LARGE_CHUNK_STEP;
    let overflow = LARGE_CHUNK_STEP;
    let reserve =
        // SAFETY: the reserved chunk is never moved.
        |ring: &mut UploadRing, size| unsafe { ring.reserve(&graphics, size, 4) }.unwrap().2;

    // Frame 0 allocates an oversized 8 MiB chunk.
    assert!(reserve(&mut ring, huge));
    ring.rewind_at(0);
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + huge);

    // Frame 1 overflows the 512 KiB retained chunk by 1 MiB. Since 8 MiB > 4 * 1 MiB,
    // it must skip the 8 MiB chunk and allocate a right-sized 1 MiB chunk instead.
    assert!(reserve(&mut ring, overflow));
    ring.rewind_at(SPARE_NS / 2);
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + huge + overflow);

    // Subsequent 1 MiB overflows reuse the 1 MiB chunk while the 8 MiB chunk expires.
    assert!(!reserve(&mut ring, overflow));
    ring.rewind_at(SPARE_NS);
    // SAFETY: nothing was ever submitted.
    unsafe { ring.release_unused() };
    assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + overflow);
}

#[test]
fn large_chunks_round_to_one_mib_instead_of_doubling() {
    assert_eq!(chunk_capacity(1), MIN_CHUNK_SIZE);
    assert_eq!(chunk_capacity(300 * 1024), 512 * 1024);
    assert_eq!(chunk_capacity(LARGE_CHUNK_STEP), LARGE_CHUNK_STEP);
    assert_eq!(chunk_capacity(42 * (1 << 20) + 4096), 43 * (1 << 20));
}

#[test]
fn spare_fit_rejects_oversized_unused_transient_chunks() {
    let huge = 20 * LARGE_CHUNK_STEP;
    assert!(
        chunk_oversized(1, 0, huge, 600 * 1024),
        "600 KiB overflow must not keep a 20 MiB chunk warm"
    );
    assert!(
        !chunk_oversized(1, 0, huge, 5 * LARGE_CHUNK_STEP),
        "5 MiB upload fits 4x cap of 20 MiB chunk"
    );
    assert!(
        !chunk_oversized(1, 4096, huge, 4),
        "chunk already active this frame accepts tail writes"
    );
    assert!(
        !chunk_oversized(0, 0, RETAINED_BYTES, 4),
        "retained chunk 0 is always eligible"
    );
}
