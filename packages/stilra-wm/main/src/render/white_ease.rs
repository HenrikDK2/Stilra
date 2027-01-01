//! Eased SDR white for panel brightness requests: the white moves to the requested value over
//! 300 ms, then is stored per monitor and signalled once through MaxFALL.
use crate::state::State;
use crate::{prelude::*, render::brightness_white::BrightnessWhiteState};
pub(super) use wm_view_model::white_ease::{EASE_NS, Ease, WhiteEase};

/// White ease behaviour of the compositor.
pub(crate) trait WhiteEaseState {
    /// A white ease needs the frame clock.
    fn white_ease_active(&self) -> bool;
    /// MaxFALL white to commit once, after the ease ended.
    fn take_max_fall_signal(&mut self) -> Option<u16>;
    /// Per frame at the frame time `now`: runs the ease of every monitor.
    fn advance_white_ease(&mut self, now: u64);
    fn advance_ease(&mut self, now: u64);
}

impl WhiteEaseState for State {
    #[inline]
    fn white_ease_active(&self) -> bool {
        self.render.color_control.monitor.eased.active() || self.views.easing()
    }

    #[inline]
    fn take_max_fall_signal(&mut self) -> Option<u16> {
        self.render.color_control.monitor.eased.signal.take()
    }

    fn advance_white_ease(&mut self, now: u64) {
        if self.white_ease_active() {
            self.every_view(|state| state.advance_ease(now));
        }
    }

    fn advance_ease(&mut self, now: u64) {
        let Some(ease) = &mut self.render.color_control.monitor.eased.ease else {
            return;
        };

        let progress = (now.saturating_sub(ease.start_ns) as f64 / ease.duration_ns as f64).min(1.);
        let nits = ease.from + (ease.to - ease.from) * progress;
        let step = nits.round().clamp(1., f64::from(u16::MAX)) as u16;
        let (shown, brightness) = (ease.shown, ease.brightness);

        // Another runtime white during the ease wins.
        if shown.is_some() && self.render.color_control.white() != shown {
            self.render.color_control.monitor.eased.ease = None;

            return;
        }

        if progress >= 1. {
            self.render.color_control.monitor.eased.ease = None;

            self.settle_brightness(brightness, step);

            return;
        }

        if shown != Some(step) {
            if let Some(ease) = &mut self.render.color_control.monitor.eased.ease {
                ease.shown = Some(step);
            }

            self.render.color_control.monitor.white = Some(step);
            self.retune();
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn pending_brightness_starts_at_visible_white_and_yields_to_an_explicit_change() {
    use super::output_color::{self, Settings};

    let mut scene = crate::testing::scene::Scene::new(1);
    let state = &mut scene.state;
    let mut settings = Settings {
        white: None,
        frame_average: None,
        peak: None,
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    output_color::start_with_target(state, settings.clone(), wm_core::pixels::Pixels::Pending);

    state.set_brightness(70);
    state.set_brightness(30);
    let ease = state
        .render
        .color_control
        .monitor
        .eased
        .ease
        .as_ref()
        .unwrap();
    let first = ease.start_ns;
    let halfway = first + ease.duration_ns / 2;
    state.advance_white_ease(first);
    assert_eq!(state.render.color_control.white(), Some(200));
    state.advance_white_ease(halfway);
    let eased = state.render.color_control.white().unwrap();
    assert_ne!(eased, 200);

    state.set_brightness(50);
    let ease = state
        .render
        .color_control
        .monitor
        .eased
        .ease
        .as_ref()
        .unwrap();
    assert_eq!(ease.from, f64::from(eased));
    let end = ease.start_ns + ease.duration_ns;
    state.set_reference_white(222);
    state.advance_white_ease(end);
    assert_eq!(state.render.color_control.white(), Some(222));
    assert_eq!(state.take_max_fall_signal(), None);

    state.set_brightness(60);
    settings.white = Some(123);
    output_color::reload(state, |_| settings.clone());
    assert!(!state.white_ease_active());
    assert_eq!(state.render.color_control.white(), None);
    assert_eq!(
        state
            .render
            .output_color
            .as_ref()
            .unwrap()
            .description
            .luminance
            .reference_white,
        123.,
    );
}
