//! The session's login reveal, started as a fresh session after a display handoff.

use super::Fixture;
use crate::render::animation::login::AnimationLoginState as _;
use crate::render::animation::session::AnimationSessionState as _;
use std::time::Duration;

impl Fixture {
    /// Starts the login reveal on every output: over the greeter's own copied
    /// picture (`content`, retained) or over a black neutral frame.
    /// Returns whether a black reveal runs.
    pub fn login_reveal(&mut self, content: bool) -> bool {
        let outputs: Vec<u32> = if content {
            self.state.outputs.iter().map(|output| output.id).collect()
        } else {
            Vec::new()
        };
        self.state.begin_login(&outputs);
        self.state.reveal_login();
        let shading = self.state.render.anim.scene_overlay();
        // The product loop draws after the wakeup that started the session.
        self.after_wakeup().expect("draw the reveal");
        crate::testing::Control::advance(self, Duration::ZERO);
        shading
    }
}
