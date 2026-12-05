use crate::mutation::{Rng, mutate};
use std::panic::{self, AssertUnwindSafe};
use std::time::{Duration, Instant};

/// Mutated inputs per sample in a normal test run.
const DEFAULT_ITERATIONS: u64 = 150;

/// One input may take this long before it counts as a hang.
const SLOW_INPUT: Duration = Duration::from_secs(2);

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
/// ```
/// stilra_test::robustness("example", &[b"key = value"], |bytes| {
///     let _ = std::str::from_utf8(bytes);
/// });
/// ```
pub fn robustness(name: &str, samples: &[&[u8]], mut parse: impl FnMut(&[u8])) {
    let iterations = env_number("STILRA_ROBUSTNESS_ITERATIONS", DEFAULT_ITERATIONS);
    let seed = env_number("STILRA_ROBUSTNESS_SEED", 0);

    for (index, sample) in samples.iter().enumerate() {
        try_input(name, "unmodified sample", index, sample, &mut parse);

        let mut rng = Rng::new(seed ^ ((index as u64 + 1) << 32));

        for iteration in 0..iterations {
            let input = mutate(sample, &mut rng);
            let label = format!("seed {seed} iteration {iteration}");
            try_input(name, &label, index, &input, &mut parse);
        }
    }
}

fn try_input(name: &str, label: &str, sample: usize, input: &[u8], parse: &mut impl FnMut(&[u8])) {
    let started = Instant::now();
    let result = panic::catch_unwind(AssertUnwindSafe(|| parse(input)));
    let elapsed = started.elapsed();

    assert!(
        result.is_ok(),
        "{name}: panic on sample {sample}, {label}\ninput ({} bytes): {}",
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
