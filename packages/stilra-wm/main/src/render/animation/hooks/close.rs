use super::State;

/// Hooks close behaviour of the compositor.
pub(crate) trait HooksCloseState {
    /// The renderer that holds these snapshots goes away.
    fn drop_textured_ghosts(&mut self);
}

impl HooksCloseState for State {
    #[inline]
    fn drop_textured_ghosts(&mut self) {
        self.render.anim.ghosts.retain(|ghost| !ghost.textured);
    }
}
