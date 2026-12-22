//! Outputs that still show the greeter's own last picture after a display
//! handoff: they skip the black reveal and briefly wait for the wallpaper.
use crate::state::State;
use std::collections::HashSet;

/// The longest the first present waits for the wallpaper's first buffer.
const HOLD_NS: u64 = 500_000_000;

#[derive(Default)]
pub(crate) struct Login {
    /// Output ids whose neutral frame was retained and holds content.
    content: HashSet<u32>,
    until: Option<u64>,
}

impl State {
    /// `outputs` kept the greeter's picture (retained and content, per connector).
    /// Call before the first reveal.
    pub(crate) fn begin_login(&mut self, outputs: &[u32]) {
        let now = stilra_sys::time::monotonic_ns();
        let login = &mut self.render.anim.login;
        login.content = outputs.iter().copied().collect();
        login.until = (!outputs.is_empty()).then_some(now + HOLD_NS);
    }

    pub(super) fn login_content(&self) -> HashSet<u32> {
        self.render.anim.login.content.clone()
    }

    /// The deadline the first present may wait for, while an output with content
    /// has no mapped wallpaper yet. Ends for good once it passes or is met.
    pub(crate) fn login_hold(&mut self, now: u64) -> Option<u64> {
        let until = self.render.anim.login.until?;
        let waiting = self.outputs.iter().any(|output| {
            self.render.anim.login.content.contains(&output.id)
                && !self.surfaces.iter().any(|surface| {
                    surface.wallpaper_source()
                        && surface
                            .rect
                            .is_some_and(|rect| !rect.clip(output.canvas).is_empty())
                })
        });
        if now < until && waiting {
            return Some(until);
        }
        self.render.anim.login.until = None;
        None
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::render::animation::Settings;
    use crate::state::State;
    use stilra_color::Rgba;

    fn state() -> State {
        let (harness, _client) = crate::testing::PassHarness::new(false);
        let (_display, mut state) = harness.into_parts();
        state.render.anim.settings = Settings::default();
        state.clock.presentation = true;
        state
    }

    #[stilra_unit::test]
    fn only_outputs_with_content_skip_the_black_reveal() {
        let mut state = state();
        state.begin_login(&[]);
        state.reveal_login();
        assert!(
            state.render.anim.scene_overlay(),
            "no content keeps the fade"
        );
        let mut state = self::state();
        let id = state.outputs[0].id;
        state.begin_login(&[id + 1]);
        state.reveal_login();
        let canvas = state.outputs[0].canvas;
        assert_eq!(
            state.render.anim.session_shades(canvas).next(),
            Some((canvas, Rgba::opaque(0, 0, 0))),
            "another output's content does not skip this one"
        );
        let mut state = self::state();
        state.begin_login(&[id]);
        state.reveal_login();
        assert!(!state.render.anim.scene_overlay());
    }

    #[stilra_unit::test]
    fn the_first_present_waits_at_most_the_hold_for_a_wallpaper() {
        let mut state = state();
        assert_eq!(state.login_hold(0), None, "no content, no wait");
        let id = state.outputs[0].id;
        state.begin_login(&[id]);
        let until = state.render.anim.login.until.unwrap();
        let start = until - super::HOLD_NS;
        assert_eq!(state.login_hold(start), Some(until));
        assert_eq!(state.login_hold(until), None);
        assert_eq!(state.login_hold(start), None, "a passed hold never returns");
    }
}
