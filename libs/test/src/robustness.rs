use crate::mutation::{Rng, mutate};
use std::panic::{self, AssertUnwindSafe};
use std::time::{Duration, Instant};
use stilra_sys::allocation_probe::AllocationProbe;

/// Mutated inputs per sample in a normal test run.
const DEFAULT_ITERATIONS: u64 = 150;

/// One input may take this long before it counts as a hang.
const SLOW_INPUT: Duration = Duration::from_secs(2);

/// Largest single allocation one input may cause: `per_byte` times the input
/// length plus `floor`.
///
/// The check only runs in test binaries that install
/// [`AllocationProbe`](stilra_sys::allocation_probe::AllocationProbe) as the
/// `#[global_allocator]`; without it the cap is ignored.
#[derive(Clone, Copy, Debug)]
pub struct AllocationCap {
    pub per_byte: usize,
    pub floor: usize,
}

impl Default for AllocationCap {
    fn default() -> Self {
        Self {
            per_byte: 64,
            floor: 1 << 20,
        }
    }
}

impl AllocationCap {
    fn limit(self, input_len: usize) -> usize {
        input_len
            .saturating_mul(self.per_byte)
            .saturating_add(self.floor)
    }
}

/// Checks that `parse` survives damaged copies of valid `samples`.
///
/// Each sample is tried as is, then with seeded random edits: truncation,
/// bit flips, duplicated or deleted ranges, inflated length fields and noise.
/// `parse` must return, whatever it returns; a panic or an input slower than
/// two seconds fails the test and prints the seed, iteration and input so the
/// case can be pinned as a regression sample.
///
/// `STILRA_ROBUSTNESS_ITERATIONS` sets mutations per sample (`just
/// robustness` raises it) and `STILRA_ROBUSTNESS_SEED` varies the sequence.
///
/// With `AllocationProbe` installed, one input allocating more than the
/// default [`AllocationCap`] fails too; see [`robustness_capped`] to change it.
///
/// ```
/// stilra_test::robustness("example", &[b"key = value"], |bytes| {
///     let _ = std::str::from_utf8(bytes);
/// });
/// ```
pub fn robustness(name: &str, samples: &[&[u8]], parse: impl FnMut(&[u8])) {
    robustness_capped(name, samples, AllocationCap::default(), parse);
}

/// [`robustness`] with a custom allocation cap for parsers that legitimately
/// expand their input.
///
/// ```
/// use stilra_test::AllocationCap;
///
/// let cap = AllocationCap { per_byte: 1024, floor: 1 << 16 };
/// stilra_test::robustness_capped("example", &[b"abc"], cap, |bytes| {
///     let _ = bytes.to_vec();
/// });
/// ```
pub fn robustness_capped(
    name: &str,
    samples: &[&[u8]],
    cap: AllocationCap,
    mut parse: impl FnMut(&[u8]),
) {
    let iterations = env_number("STILRA_ROBUSTNESS_ITERATIONS", DEFAULT_ITERATIONS);
    let seed = env_number("STILRA_ROBUSTNESS_SEED", 0);

    for (index, sample) in samples.iter().enumerate() {
        try_input(name, "unmodified sample", index, sample, cap, &mut parse);

        let mut rng = Rng::new(seed ^ ((index as u64 + 1) << 32));

        for iteration in 0..iterations {
            let input = mutate(sample, &mut rng);
            let label = format!("seed {seed} iteration {iteration}");
            try_input(name, &label, index, &input, cap, &mut parse);
        }
    }
}

fn try_input(
    name: &str,
    label: &str,
    sample: usize,
    input: &[u8],
    cap: AllocationCap,
    parse: &mut impl FnMut(&[u8]),
) {
    AllocationProbe::reset();
    let started = Instant::now();
    let result = panic::catch_unwind(AssertUnwindSafe(|| parse(input)));
    let elapsed = started.elapsed();
    let largest = AllocationProbe::largest().unwrap_or(0);
    let limit = cap.limit(input.len());

    assert!(
        result.is_ok(),
        "{name}: panic on sample {sample}, {label}\ninput ({} bytes): {}",
        input.len(),
        describe(input)
    );
    assert!(
        largest <= limit,
        "{name}: allocation of {largest} bytes (cap {limit}) on sample {sample}, {label}\n\
         input ({} bytes): {}",
        input.len(),
        describe(input)
    );
    assert!(
        elapsed < SLOW_INPUT,
        "{name}: {elapsed:?} on sample {sample}, {label}\ninput ({} bytes): {}",
        input.len(),
        describe(input)
    );
}

/// Rust byte-string literal of the input, ready to paste into a regression test.
fn describe(input: &[u8]) -> String {
    let escaped: String = input
        .iter()
        .take(512)
        .flat_map(|&byte| std::ascii::escape_default(byte))
        .map(char::from)
        .collect();
    let more = if input.len() > 512 { "..." } else { "" };

    format!("b\"{escaped}{more}\"")
}

fn env_number(variable: &str, default: u64) -> u64 {
    std::env::var(variable)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::robustness;
    use stilra_sys::allocation_probe::AllocationProbe;

    #[global_allocator]
    static ALLOCATOR: AllocationProbe = AllocationProbe;

    #[test]
    #[should_panic(expected = "allocation of")]
    fn reports_an_input_sized_allocation_blowup() {
        robustness("allocates", &[b"abcdef"], |bytes| {
            drop(vec![0u8; (64 << 20) + bytes.len()]);
        });
    }

    #[test]
    #[should_panic(expected = "panic on sample 0")]
    fn reports_a_panicking_parser() {
        robustness("panics", &[b"abcdef"], |bytes| {
            assert!(bytes.len() > 6 || bytes == b"abcdef")
        });
    }

    #[test]
    fn mutations_are_deterministic() {
        let mut first = Vec::new();
        let mut second = Vec::new();

        robustness("first", &[b"hello world"], |bytes| {
            first.push(bytes.to_vec())
        });
        robustness("second", &[b"hello world"], |bytes| {
            second.push(bytes.to_vec())
        });

        assert_eq!(first, second);
    }
}
