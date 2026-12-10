use super::{Renderer, Result, State};

impl Renderer {
    pub(super) fn resize_headless(&mut self, state: &mut State) -> Result<()> {
        if self
            .core
            .canvas
            .resize_offscreen(state.w as u32, state.h as u32)?
        {
            self.propagation.clear();
            self.caches.clear();
            state.dirty.add(state.bounds());
        }

        Ok(())
    }
}
