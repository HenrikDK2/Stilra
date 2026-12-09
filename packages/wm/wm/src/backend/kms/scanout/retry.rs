//! Bounded TEST_ONLY retries of a scanout request.

/// Runs `step` up to `attempts` times until it yields a result tested by the device.
/// `None` means every attempt was refused and the last request is untested.
pub(super) fn tested_within<T>(attempts: usize, mut step: impl FnMut() -> Option<T>) -> Option<T> {
    (0..attempts).find_map(|_| step())
}

#[cfg(test)]
mod tests {
    use super::tested_within;

    #[test]
    fn exhausted_retries_report_no_tested_request() {
        let mut calls = 0;
        let result = tested_within(3, || {
            calls += 1;
            None::<u32>
        });

        assert_eq!((result, calls), (None, 3));
        assert_eq!(tested_within(3, || Some(7)), Some(7));
    }
}
