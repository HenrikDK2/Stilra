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
