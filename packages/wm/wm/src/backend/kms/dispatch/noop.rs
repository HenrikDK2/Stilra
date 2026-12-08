use stilra_sys::evdev;

/// Zero-valued relative axes and MSC noise framed by SYN reports: nothing to deliver.
/// A lone SYN stays, since it ends a frame split across reads or a SYN_DROPPED resync.
pub(super) fn is_noop(batch: &[evdev::InputEvent]) -> bool {
    let noise = |e: &evdev::InputEvent| e.kind == 4 || (e.kind == 2 && e.value == 0);
    let syn = |e: &evdev::InputEvent| e.kind == 0 && e.code == 0;

    batch.iter().any(noise) && batch.iter().all(|e| noise(e) || syn(e))
}

#[cfg(test)]
mod tests {
    use super::is_noop;
    use stilra_sys::evdev;

    fn ev(kind: u16, code: u16, value: i32) -> evdev::InputEvent {
        evdev::InputEvent {
            kind,
            code,
            value,
            ..Default::default()
        }
    }

    #[test]
    fn idle_reports_are_dropped_and_real_ones_kept() {
        assert!(is_noop(&[ev(2, 0, 0), ev(2, 1, 0), ev(0, 0, 0)]));
        assert!(is_noop(&[ev(4, 4, 7), ev(0, 0, 0)]));
        assert!(!is_noop(&[ev(0, 0, 0)]));
        assert!(!is_noop(&[ev(2, 0, 3), ev(0, 0, 0)]));
        assert!(!is_noop(&[ev(2, 0, 0), ev(1, 272, 1), ev(0, 0, 0)]));
        assert!(!is_noop(&[ev(2, 0, 0), ev(0, 3, 0)]));
    }
}
