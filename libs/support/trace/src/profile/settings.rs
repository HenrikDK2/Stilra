//! Start settings for [`start_with`](super::start_with).

/// How a recording starts. Ring size and spilling are fixed by the first recording of the
/// process (the rings are sized once); the heap sampler is re-armed by every start.
///
/// ```
/// let settings = stilra_trace::profile::Settings {
///     heap_sample_kib: Some(512),
///     ..Default::default()
/// };
/// assert!(!settings.spill);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Ring budget in MiB (1..=256) when events stay in memory. `STILRA_PROFILE_RING_MIB` wins;
    /// `None` keeps the process default. Unused once `spill` is active.
    pub ring_mib: Option<usize>,
    /// Hand full lanes to the disk writer, as `STILRA_PROFILE=1` does: the whole window is
    /// kept and the RAM buffer stays a few MiB. Falls back to the rings if the disk is unusable.
    pub spill: bool,
    /// Mean live-heap sampling interval in KiB; `Some(0)` leaves the sampler off and
    /// `STILRA_HEAP_SAMPLE_KIB` wins. `None` leaves the sampler as it is.
    pub heap_sample_kib: Option<usize>,
}

pub(super) fn heap_kib(requested: Option<usize>) -> Option<usize> {
    let requested = requested?;

    Some(
        std::env::var("STILRA_HEAP_SAMPLE_KIB")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(requested),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_heap_request_changes_nothing() {
        assert_eq!(heap_kib(None), None);
    }
}
