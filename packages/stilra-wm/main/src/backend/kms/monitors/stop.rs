//! Turning CRTCs off without waiting for the driver, which may still show the last frame.
use std::io;
use stilra_sys_display::drm;
use wm_kms::heads::off;

use crate::backend::kms::frame_trace::EBUSY;

/// Between two attempts while the driver is busy.
const AGAIN_NS: u64 = 20_000_000;

/// A frame that takes longer never completes; the CRTC then stays as it is.
const LIMIT_NS: u64 = 800_000_000;

/// CRTCs that nobody uses any more.
struct Stop {
    crtcs: Vec<u32>,
    /// What they showed, for the log.
    name: String,
    at: u64,
    until: u64,
}

#[derive(Default)]
pub(super) struct Stops(Vec<Stop>);

impl Stops {
    pub(super) fn add(&mut self, crtcs: Vec<u32>, name: &str, now: u64) {
        self.0.push(Stop {
            crtcs,
            name: name.to_owned(),
            at: now,
            until: now.saturating_add(LIMIT_NS),
        });
    }

    /// When to call [`Self::step`] next.
    pub(super) fn next(&self) -> Option<u64> {
        self.0.iter().map(|stop| stop.at).min()
    }

    /// Turns off what is due, but none that is `used` again. Returns whether one went off.
    pub(super) fn step(&mut self, card: &drm::Card, used: &[u32], now: u64) -> bool {
        self.run(used, now, |crtcs| {
            off::request(card, crtcs)?.commit(drm::NONBLOCK | drm::ALLOW_MODESET, 0)
        })
    }

    fn run(
        &mut self,
        used: &[u32],
        now: u64,
        mut commit: impl FnMut(&[u32]) -> io::Result<()>,
    ) -> bool {
        let mut stopped = false;

        self.0.retain_mut(|stop| {
            if stop.at > now {
                return true;
            }

            // perf-ok: small fixed list (one per monitor).
            stop.crtcs.retain(|crtc| !used.contains(crtc));

            if stop.crtcs.is_empty() {
                return false;
            }

            match commit(&stop.crtcs) {
                Ok(()) => stopped = true,
                Err(error) if error.raw_os_error() == Some(EBUSY) && now < stop.until => {
                    stop.at = now.saturating_add(AGAIN_NS);
                    return true;
                }
                Err(error) => {
                    let name = stop.name.as_str();
                    stilra_log::warn!("kms", output = name, "turning the monitor off: {error}");
                }
            }

            false
        });

        stopped
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn a_busy_crtc_is_tried_again_for_a_while_and_never_when_it_is_used() {
    let busy = || Err(io::Error::from_raw_os_error(EBUSY));
    let mut stops = Stops::default();
    stops.add(vec![7], "DP-1", 100);
    let mut asked = Vec::new();

    let mut step = |stops: &mut Stops, used: &[u32], now, answer: io::Result<()>| {
        stops.run(used, now, |crtcs| {
            asked.push(crtcs.to_vec());
            match &answer {
                Ok(()) => Ok(()),
                Err(_) => busy(),
            }
        })
    };

    assert!(!step(&mut stops, &[], 100, busy()));
    assert_eq!(stops.next(), Some(100 + AGAIN_NS));
    assert!(!step(&mut stops, &[], 101, Ok(())), "not due yet");
    assert!(step(&mut stops, &[], 100 + AGAIN_NS, Ok(())));
    assert_eq!(stops.next(), None);

    // A new monitor took the CRTC meanwhile.
    stops.add(vec![7, 8], "DP-1", 200);
    assert!(step(&mut stops, &[7], 200, Ok(())));

    // A frame that never completes holds nobody up.
    stops.add(vec![9], "DP-2", 300);
    assert!(!step(&mut stops, &[], 300 + LIMIT_NS, busy()));
    assert_eq!(stops.next(), None);
    assert_eq!(asked, [vec![7], vec![7], vec![8], vec![9]]);
}
