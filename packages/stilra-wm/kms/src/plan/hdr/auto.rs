//! `hdr = auto`: when an output signals HDR. One machine per output; it only
//! decides, the backend applies the decision through the HDR switch path.

use std::time::{Duration, Instant};

/// How long HDR signalling outlasts the last visible HDR content, so a brief
/// gap (a player restarting, a seek, a window swap) does not flicker the display.
pub const HOLD: Duration = Duration::from_secs(5);

/// How long after a refused switch the machine waits before asking again.
const RETRY: Duration = Duration::from_secs(30);

/// Whether a connector signals HDR because HDR content is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Engaged(pub bool);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Auto {
    engaged: bool,
    /// The content went away at this instant while engaged.
    gone: Option<Instant>,
    /// No switch is tried before this instant (after a refusal).
    blocked_until: Option<Instant>,
}

impl Auto {
    /// Whether the output signals HDR for content now.
    pub fn engaged(&self) -> bool {
        self.engaged
    }

    /// The output signals `engaged` whatever this machine last decided (a new
    /// connector planned from the options, a runtime mode): follow it, with a fresh hold.
    pub fn sync(&mut self, engaged: bool) {
        if self.engaged != engaged {
            self.engaged = engaged;
            self.gone = None;
        }
    }

    /// Feeds whether the output shows HDR content at `now`. `Some(on)` when the
    /// signalling must change to `on`; the caller then calls `refused` if the
    /// switch did not happen.
    pub fn step(&mut self, now: Instant, content: bool) -> Option<bool> {
        if self.blocked_until.is_some_and(|until| now >= until) {
            self.blocked_until = None;
        }

        if content {
            self.gone = None;

            if self.engaged || self.blocked_until.is_some() {
                return None;
            }

            self.engaged = true;
            return Some(true);
        }

        if !self.engaged {
            return None;
        }

        let gone = *self.gone.get_or_insert(now);

        if self.blocked_until.is_some() || now.duration_since(gone) < HOLD {
            return None;
        }

        self.engaged = false;
        self.gone = None;

        Some(false)
    }

    /// The switch `step` asked for did not happen: undo it and retry later.
    pub fn refused(&mut self, now: Instant, wanted: bool) {
        self.engaged = !wanted;
        self.gone = (!wanted).then_some(now);
        self.blocked_until = Some(now + RETRY);
    }

    /// When `step` next needs to run without other news: the end of the hold, or
    /// of the wait after a refusal.
    pub fn deadline(&self) -> Option<Instant> {
        self.gone
            .map(|gone| gone + HOLD)
            .into_iter()
            .chain(self.blocked_until)
            .max()
    }

    /// Why the output signals what it does, for diagnostics.
    pub fn reason(&self, signalling_hdr: bool, now: Instant) -> &'static str {
        match (signalling_hdr, self.gone) {
            (true, Some(_)) => "no hdr content, holding for a few seconds",
            (true, None) => "hdr content visible",
            (false, _) if self.blocked_until.is_some_and(|until| now < until) => {
                "hdr content visible, switch refused"
            }
            (false, _) => "no hdr content",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> Instant {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

        *START.get_or_init(Instant::now) + Duration::from_secs(seconds)
    }

    #[test]
    fn starts_sdr_and_stays_without_content() {
        let mut auto = Auto::default();

        assert_eq!(auto.step(at(0), false), None);
        assert_eq!(auto.step(at(60), false), None);
        assert!(!auto.engaged());
        assert_eq!(auto.deadline(), None);
    }

    #[test]
    fn content_appearing_engages_once() {
        let mut auto = Auto::default();

        assert_eq!(auto.step(at(0), true), Some(true));
        assert_eq!(auto.step(at(1), true), None);
        assert!(auto.engaged());
    }

    #[test]
    fn holds_then_releases() {
        let mut auto = Auto::default();
        auto.step(at(0), true);

        assert_eq!(auto.step(at(10), false), None);
        assert_eq!(auto.deadline(), Some(at(10) + HOLD));
        assert_eq!(auto.step(at(14), false), None);
        assert!(auto.engaged());
        assert_eq!(auto.step(at(15), false), Some(false));
        assert!(!auto.engaged());
        assert_eq!(auto.deadline(), None);
    }

    #[test]
    fn a_gap_shorter_than_the_hold_does_not_switch() {
        let mut auto = Auto::default();
        auto.step(at(0), true);

        assert_eq!(auto.step(at(10), false), None);
        assert_eq!(auto.step(at(13), true), None);
        assert_eq!(auto.deadline(), None);
        // The hold restarts with the next gap.
        assert_eq!(auto.step(at(20), false), None);
        assert_eq!(auto.step(at(24), false), None);
        assert_eq!(auto.step(at(25), false), Some(false));
    }

    #[test]
    fn refusal_reverts_and_retries_later() {
        let mut auto = Auto::default();

        assert_eq!(auto.step(at(0), true), Some(true));
        auto.refused(at(0), true);
        assert!(!auto.engaged());
        assert_eq!(auto.step(at(1), true), None);
        assert_eq!(auto.step(at(29), true), None);
        assert_eq!(auto.step(at(30), true), Some(true));
    }

    #[test]
    fn refused_release_keeps_hdr() {
        let mut auto = Auto::default();
        auto.step(at(0), true);
        auto.step(at(1), false);

        assert_eq!(auto.step(at(6), false), Some(false));
        auto.refused(at(6), false);
        assert!(auto.engaged());
        assert_eq!(auto.step(at(7), false), None);
        assert_eq!(auto.deadline(), Some(at(36)));
        assert_eq!(auto.step(at(12), false), None);
        assert_eq!(auto.step(at(36), false), Some(false));
    }

    #[test]
    fn hot_plug_follows_what_the_new_connector_signals() {
        let mut auto = Auto::default();
        auto.step(at(0), true);
        // The new connector was planned SDR.
        auto.sync(false);

        assert!(!auto.engaged());
        assert_eq!(auto.step(at(1), false), None);
        assert_eq!(auto.step(at(2), true), Some(true));

        // The new connector was planned HDR, no content: it holds, then leaves.
        auto.sync(false);
        auto.sync(true);
        assert_eq!(auto.step(at(3), false), None);
        assert_eq!(auto.step(at(8), false), Some(false));
    }

    #[test]
    fn a_refusal_wakes_the_loop_once_it_may_retry() {
        let mut auto = Auto::default();
        auto.step(at(0), true);
        auto.refused(at(0), true);

        assert_eq!(auto.deadline(), Some(at(30)));
        assert_eq!(auto.step(at(30), false), None);
        assert_eq!(auto.deadline(), None);
    }

    #[test]
    fn lock_hides_content_and_the_hold_applies() {
        // A locked session shows no client surface: the caller feeds `false`.
        let mut auto = Auto::default();
        auto.step(at(0), true);

        assert_eq!(auto.step(at(1), false), None);
        assert_eq!(auto.step(at(3), false), None);
        // Unlocked within the hold: content returns, no switch happened.
        assert_eq!(auto.step(at(4), true), None);
        assert!(auto.engaged());
        // A long lock releases HDR and unlocking engages again.
        assert_eq!(auto.step(at(10), false), None);
        assert_eq!(auto.step(at(16), false), Some(false));
        assert_eq!(auto.step(at(20), true), Some(true));
    }

    #[test]
    fn reasons() {
        let mut auto = Auto::default();
        assert_eq!(auto.reason(false, at(0)), "no hdr content");

        auto.step(at(0), true);
        assert_eq!(auto.reason(true, at(1)), "hdr content visible");

        auto.step(at(2), false);
        assert!(auto.reason(true, at(3)).contains("holding"));

        auto.refused(at(10), true);
        assert_eq!(
            auto.reason(false, at(11)),
            "hdr content visible, switch refused"
        );
    }
}
