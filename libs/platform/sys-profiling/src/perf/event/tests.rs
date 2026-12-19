use super::*;

fn body(ip: u64, chain: &[u64]) -> Vec<u8> {
    [ip, 7 << 32 | 7, 1234, chain.len() as u64]
        .into_iter()
        .chain(chain.iter().copied())
        .flat_map(u64::to_ne_bytes)
        .collect()
}

#[test]
fn kernel_samples_are_requested_only_when_asked() {
    assert_eq!(attr(199, 4096, true)[5] & FLAG_EXCLUDE_KERNEL, 0);
    assert_ne!(attr(199, 4096, false)[5] & FLAG_EXCLUDE_KERNEL, 0);
    // Callchains stay user-only either way: a kernel sample is attributed to its syscall site.
    assert_ne!(attr(199, 4096, true)[5] & FLAG_EXCLUDE_CALLCHAIN_KERNEL, 0);
}

#[test]
fn kernel_sample_keeps_the_user_call_path() {
    let chain = [CONTEXT_FLOOR + 0x200, 0x4000, 0x5000];
    let sample = sample(&body(0xffff_ffff_8100_0000, &chain), true).unwrap();
    assert!(sample.kernel);
    assert_eq!(sample.frames, [0x4000, 0x5000]);
    assert_eq!((sample.tid, sample.time_ns), (7, 1234));
    assert!(!super::sample(&body(0x4000, &chain), false).unwrap().kernel);
}

/// A ring over private anonymous memory laid out like a perf mmap: one metadata page
/// and a `data`-byte area. `fd` -1 makes the drop's `close` a harmless EBADF.
fn fake_ring(data: usize) -> Ring {
    let map_len = PAGE + data;
    // SAFETY: fresh private anonymous mapping owned by the returned ring.
    let base = unsafe {
        mmap(
            ptr::null_mut(),
            map_len,
            PROT_READ | PROT_WRITE,
            stilra_sys::syscall::MAP_PRIVATE | stilra_sys::syscall::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    assert_ne!(base as usize, MAP_FAILED);
    Ring {
        tid: 0,
        fd: -1,
        base,
        map_len,
    }
}

/// Write `bytes` into the data area at ring offset `at`, wrapping at the end.
fn put(ring: &Ring, at: usize, bytes: &[u8]) {
    let data = ring.map_len - PAGE;
    for (index, byte) in bytes.iter().enumerate() {
        // SAFETY: the offset is reduced modulo the data area inside the mapping.
        unsafe { *ring.base.cast::<u8>().add(PAGE + (at + index) % data) = *byte };
    }
}

fn record(kind: u32, payload: &[u8]) -> Vec<u8> {
    let size = (8 + payload.len()) as u16;
    let mut bytes = kind.to_ne_bytes().to_vec();
    bytes.extend(0u16.to_ne_bytes());
    bytes.extend(size.to_ne_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

#[test]
fn a_record_that_wraps_the_ring_end_is_read_whole() {
    let ring = fake_ring(PAGE);
    let bytes = record(RECORD_SAMPLE, &body(0x4000, &[0x5000, 0x6000]));
    let tail = (PAGE - 16) as u64;
    put(&ring, PAGE - 16, &bytes);
    ring.word(TAIL).store(tail, Relaxed);
    ring.word(HEAD).store(tail + bytes.len() as u64, Relaxed);

    let (mut out, mut lost) = (Vec::new(), 0);
    ring.drain(&mut out, &mut lost);

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].frames, [0x5000, 0x6000]);
    assert_eq!(ring.word(TAIL).load(Relaxed), tail + bytes.len() as u64);
}

#[test]
fn a_record_longer_than_the_ring_stops_the_drain_without_panicking() {
    let ring = fake_ring(PAGE);
    // Header claims PAGE + 8 bytes while the ring holds PAGE bytes.
    let size = (PAGE + 8) as u16;
    let [lo, hi] = size.to_ne_bytes();
    put(&ring, PAGE - 8, &[9, 0, 0, 0, 0, 0, lo, hi]);
    let tail = (PAGE - 8) as u64;
    ring.word(TAIL).store(tail, Relaxed);
    ring.word(HEAD).store(tail + PAGE as u64, Relaxed);

    let (mut out, mut lost) = (Vec::new(), 0);
    ring.drain(&mut out, &mut lost);

    assert!(out.is_empty());
    assert_eq!(
        ring.word(TAIL).load(Relaxed),
        tail,
        "corrupt record must not be consumed"
    );
}

#[test]
fn a_data_area_outside_the_mapping_is_never_read() {
    for (offset, size) in [
        (1u64 << 40, PAGE as u64),
        (PAGE as u64, 1 << 40),
        (u64::MAX, 8),
        (PAGE as u64, 4),
        (8, PAGE as u64),
    ] {
        let ring = fake_ring(PAGE);
        ring.word(DATA_OFFSET).store(offset, Relaxed);
        ring.word(DATA_SIZE).store(size, Relaxed);
        assert!(ring.data_area().is_none());
        ring.word(HEAD).store(64, Relaxed);

        let (mut out, mut lost) = (Vec::new(), 0);
        ring.drain(&mut out, &mut lost);

        assert!(out.is_empty());
        assert_eq!(ring.word(TAIL).load(Relaxed), 0);
    }
}

#[test]
fn head_behind_tail_returns_immediately_without_looping() {
    let ring = fake_ring(PAGE);
    // Valid 8-byte non-sample record at offset 0 so an unbounded loop would spin forever.
    put(&ring, 0, &record(0, &[]));
    ring.word(TAIL).store(64, Relaxed);
    ring.word(HEAD).store(0, Relaxed);

    let (mut out, mut lost) = (Vec::new(), 0);
    ring.drain(&mut out, &mut lost);

    assert!(out.is_empty());
    assert_eq!(ring.word(TAIL).load(Relaxed), 64);
}

#[test]
fn tail_advancing_across_u64_max_wraps_without_overflow() {
    let ring = fake_ring(PAGE);
    let bytes = record(RECORD_SAMPLE, &body(0x4000, &[0x5000]));
    let tail = u64::MAX - 15;
    let head = tail.wrapping_add(bytes.len() as u64);
    let at = (tail % PAGE as u64) as usize;
    put(&ring, at, &bytes);
    ring.word(TAIL).store(tail, Relaxed);
    ring.word(HEAD).store(head, Relaxed);

    let (mut out, mut lost) = (Vec::new(), 0);
    ring.drain(&mut out, &mut lost);

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].frames, [0x5000]);
    assert_eq!(ring.word(TAIL).load(Relaxed), head);
}
