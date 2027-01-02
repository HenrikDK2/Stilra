use std::io;
use stilra_sys_display::drm::FlipEvent;
use wm_backend_kms::timing;
use wm_backend_kms::vblank::Vblank;

fn event(cookie: u64) -> FlipEvent {
    FlipEvent {
        sequence: 1,
        seconds: 1,
        microseconds: 0,
        crtc: 7,
        user_data: cookie,
        page_flip: false,
    }
}

#[stilra_unit::test]
fn replacement_cancels_counts_without_reusing_a_queued_callback_cookie() {
    let (mut display, mut state, mut client) = crate::backend::kms::tests::timing::cursor_state();
    let mut vblank = Vblank::default();
    let old = vblank.request(|_| Ok(())).unwrap().unwrap();
    vblank.track(old, &mut state, None);
    assert_eq!(state.surfaces[0].frames.submitted, 1);
    vblank.cancel(&mut state);
    assert_eq!(state.surfaces[0].frames.submitted, 0);
    assert_eq!(state.surfaces[0].frames.committed, 1);
    client.assert_done(&mut display, &[]);

    let fresh = vblank.request(|_| Ok(())).unwrap().unwrap();
    assert_eq!(fresh, old - 1);
    vblank.track(fresh, &mut state, None);
    assert!(!vblank.complete(&event(old)));
    assert!(vblank.pending());
    assert_eq!(state.surfaces[0].frames.submitted, 1);
    client.assert_done(&mut display, &[]);
    let mut flip = event(fresh);
    flip.page_flip = true;
    assert!(!vblank.complete(&flip));
    let fresh = event(fresh);
    assert!(vblank.complete(&fresh));
    timing::complete_callback_vblank(&mut state, &fresh);
    assert!(
        !vblank.complete(&fresh),
        "duplicate events cannot complete callbacks twice"
    );
    client.assert_done(&mut display, &[0]);
}

#[stilra_unit::test]
fn unsupported_vblank_stays_disabled_across_replacement() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let mut vblank = Vblank::default();
    assert!(
        vblank
            .request(|_| Err(io::ErrorKind::Unsupported.into()))
            .unwrap()
            .is_none()
    );
    vblank.cancel(&mut state);
    assert!(
        vblank
            .request(|_| panic!("unsupported vblank must not be retried"))
            .unwrap()
            .is_none()
    );
    assert!(!vblank.complete(&event(u64::MAX)));
}

#[stilra_unit::test]
fn rejected_vblank_request_preserves_the_next_cookie() {
    let mut vblank = Vblank::default();
    assert!(
        vblank
            .request(|_| Err(io::Error::other("driver busy")))
            .is_err()
    );
    assert_eq!(vblank.request(|_| Ok(())).unwrap(), Some(u64::MAX));
    assert_eq!(vblank.request(|_| Ok(())).unwrap(), Some(u64::MAX - 1));
}
