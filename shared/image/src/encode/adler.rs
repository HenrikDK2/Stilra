//! Adler-32 over byte runs, combinable so bands can be summed in parallel.

const MODULUS: u32 = 65521;
/// Largest run whose sums cannot overflow `u32` before reduction.
const RUN: usize = 5552;

/// Adler-32 of `bytes`.
pub(super) fn adler32(bytes: &[u8]) -> u32 {
    let mut sum = 1u32;
    let mut sum_of_sums = 0u32;

    for run in bytes.chunks(RUN) {
        for &byte in run {
            sum += u32::from(byte);
            sum_of_sums += sum;
        }

        sum %= MODULUS;
        sum_of_sums %= MODULUS;
    }

    (sum_of_sums << 16) | sum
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
