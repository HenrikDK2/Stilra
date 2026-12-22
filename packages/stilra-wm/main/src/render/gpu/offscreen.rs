use super::{Renderer, Result, State, scene};

impl Renderer {
    /// Gives the images the size of the monitor this frame is for. Client buffers stay.
    pub(super) fn fit(&mut self, state: &mut State) -> Result<()> {
        if self.core.canvas.show(scene::area(state.drawn_area()))? {
            self.propagation.clear();
            self.caches.clear();
            state.drop_gpu_targets();
            state.dirty.add(state.drawn_area());
        }

        Ok(())
    }
}
