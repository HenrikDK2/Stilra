//! Adler-32 over byte runs, combinable so bands can be summed in parallel.

use stilra_image_api::adler::{ADLER_MODULUS as MODULUS, Adler32};

/// Adler-32 of `bytes`.
pub(super) fn adler32(bytes: &[u8]) -> u32 {
    let mut sum = Adler32::new();
    sum.update(bytes);
    sum.value()
}

/// Adler-32 of `first` followed by a run of `second_len` bytes summing to `second`.
pub(super) fn combine(first: u32, second: u32, second_len: usize) -> u32 {
    let modulus = u64::from(MODULUS);
    let remainder = second_len as u64 % modulus;

    let first_sum = u64::from(first & 0xffff);
    let first_sums = u64::from(first >> 16);
    let second_sum = u64::from(second & 0xffff);
    let second_sums = u64::from(second >> 16);

    let sum = (first_sum + second_sum + modulus - 1) % modulus;
    let sums = (remainder * first_sum + first_sums + second_sums + modulus - remainder) % modulus;

    ((sums << 16) | sum) as u32
}

#[test]
fn split_and_combined_adler_match_bytewise() {
    let bytes: Vec<_> = (0..70001).map(|i| (i * 13) as u8).collect();
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &bytes {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }

    for split in [0, 1, 5551, 5552, 5553, 65521, bytes.len()] {
        let (left, right) = bytes.split_at(split);
        let mut sum = Adler32::new();
        sum.update(left);
        sum.update(right);
        assert_eq!(sum.value(), b << 16 | a);
        assert_eq!(
            combine(adler32(left), adler32(right), right.len()),
            sum.value()
        );
    }
}
