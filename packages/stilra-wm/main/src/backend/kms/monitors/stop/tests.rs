use super::*;

const SETTLED: bool = true;

fn answer(busy: bool) -> io::Result<()> {
    if busy {
        return Err(io::Error::from_raw_os_error(EBUSY));
    }

    Ok(())
}

#[stilra_unit::test]
fn a_crtc_is_off_once_the_driver_would_take_the_next_request() {
    let mut stops = Stops::default();
    stops.add(vec![7], "DP-1", 100);

    // The last frame is still under way, then the request itself.
    assert!(!stops.run(&[], (100, SETTLED), |_| answer(true)));
    assert_eq!(stops.next(), Some(100 + AGAIN_NS));
    let mut asked = 0;
    stops.run(&[], (101, SETTLED), |_| {
        asked += 1;
        Ok(())
    });
    assert_eq!(asked, 0, "not due yet");
    assert!(!stops.run(&[], (100 + AGAIN_NS, SETTLED), |_| answer(false)));
    assert!(stops.waits_for(7));
    assert!(!stops.run(&[], (100 + 2 * AGAIN_NS, SETTLED), |_| answer(true)));
    assert!(stops.waits_for(7));
    assert!(stops.run(&[], (100 + 3 * AGAIN_NS, SETTLED), |_| answer(false)));
    assert!(!stops.waits_for(7));
    assert_eq!(stops.next(), None);
}

#[stilra_unit::test]
fn a_crtc_that_is_used_again_stays_on() {
    let mut stops = Stops::default();
    stops.add(vec![7, 8], "DP-1", 200);
    let mut asked = Vec::new();
    stops.run(&[7], (200, SETTLED), |crtcs| {
        asked.push(crtcs.to_vec());
        Ok(())
    });
    assert_eq!(asked, [vec![8]]);
    assert!(!stops.run(&[7, 8], (200 + AGAIN_NS, SETTLED), |_| unreachable!()));
    assert_eq!(stops.next(), None);
}

#[stilra_unit::test]
fn only_a_driver_with_nothing_else_to_do_runs_out_of_time() {
    let mut stops = Stops::default();
    stops.add(vec![9], "DP-2", 0);
    let mut now = 0;

    // Another monitor is set up for three seconds.
    while now < 3_000_000_000 {
        assert!(!stops.run(&[], (now, !SETTLED), |_| answer(true)));
        assert!(stops.waits_for(9));
        now += AGAIN_NS;
    }

    // From then on a frame that never completes holds nobody up.
    let limit = now + LIMIT_NS;

    while stops.waits_for(9) {
        stops.run(&[], (now, SETTLED), |_| answer(true));
        now += AGAIN_NS;
        assert!(now <= limit + AGAIN_NS);
    }
}
