use stilra_sys_display::evdev;

/// Zero-valued relative axes and MSC noise framed by SYN reports: nothing to deliver.
/// A lone SYN stays, since it ends a frame split across reads or a SYN_DROPPED resync.
pub(super) fn is_noop(batch: &[evdev::InputEvent], incomplete: &mut bool) -> bool {
    let noise = |e: &evdev::InputEvent| e.kind == 4 || (e.kind == 2 && e.value == 0);
    let syn = |e: &evdev::InputEvent| e.kind == 0 && e.code == 0;

    if !*incomplete && batch.iter().any(noise) && batch.iter().all(|e| noise(e) || syn(e)) {
        return true;
    }
    *incomplete = batch.last().is_some_and(|event| !syn(event));
    false
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn split_read_delivers_report_even_with_noise() {
    let motion = evdev::InputEvent {
        kind: 2,
        code: 0,
        value: 3,
        ..Default::default()
    };
    let noise = evdev::InputEvent {
        kind: 4,
        code: 5,
        value: 100,
        ..Default::default()
    };
    let syn = evdev::InputEvent::default();
    let mut incomplete = false;
    assert!(!is_noop(&[motion], &mut incomplete));
    assert!(!is_noop(&[noise], &mut incomplete));
    assert!(!is_noop(&[noise, syn], &mut incomplete));
    assert!(is_noop(&[noise, syn], &mut incomplete));
}
