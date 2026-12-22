//! Turning CRTCs off without waiting for the driver, which may still show the last frame.
use std::io;
use stilra_sys_display::drm;
use wm_kms::heads::off;

use crate::backend::kms::frame_trace::EBUSY;

/// Between two attempts while the driver is busy.
const AGAIN_NS: u64 = 20_000_000;

/// A frame that takes longer while no other monitor changes never completes; the CRTC then
/// stays as it is.
const LIMIT_NS: u64 = 800_000_000;

/// CRTCs that nobody uses any more.
struct Stop {
    crtcs: Vec<u32>,
    /// What they showed, for the log.
    name: String,
    at: u64,
    until: u64,
    /// The driver took the request. It is through once it would take another one.
    sent: bool,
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
            sent: false,
        });
    }

    /// When to call [`Self::step`] next.
    pub(super) fn next(&self) -> Option<u64> {
        self.0.iter().map(|stop| stop.at).min()
    }

    /// Whether `crtc` may still show something.
    pub(super) fn waits_for(&self, crtc: u32) -> bool {
        // perf-ok: small fixed list (a card has at most 32 CRTCs).
        self.0.iter().any(|stop| stop.crtcs.contains(&crtc))
    }

    /// Turns off what is due, but none that is `used` again. Returns whether one went off.
    /// While the monitors are not `settled` the driver can be busy with another one.
    pub(super) fn step(
        &mut self,
        card: &drm::Card,
        used: &[u32],
        (now, settled): (u64, bool),
    ) -> bool {
        self.run(used, (now, settled), |crtcs| {
            off::request(card, crtcs)?.commit(drm::NONBLOCK | drm::ALLOW_MODESET, 0)
        })
    }

    fn run(
        &mut self,
        used: &[u32],
        (now, settled): (u64, bool),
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

            if !settled {
                stop.until = now.saturating_add(LIMIT_NS);
            }

            match commit(&stop.crtcs) {
                Ok(()) if stop.sent => stopped = true,
                Ok(()) => {
                    stop.sent = true;
                    stop.at = now.saturating_add(AGAIN_NS);
                    return true;
                }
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
mod tests;
