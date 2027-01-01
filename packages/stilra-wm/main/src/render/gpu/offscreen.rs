use super::{Renderer, Result, State, scene};
use crate::render::views::frame::ViewsFrameState as _;

impl Renderer {
    /// Gives the images the size of the monitor this frame is for. Client buffers stay.
    pub(super) fn fit(&mut self, state: &mut State) -> Result<()> {
        let area = scene::area(state.drawn_area());
        let canvas = &mut self.core.canvas;
        let resized = canvas.show(area)?;
        let abandoned = canvas.targets() != 0 && !state.owns_gpu_chain();

        if abandoned {
            let mut private = canvas.new_screen(area)?;
            canvas.swap_screen(&mut private);
            canvas.drop_screen(private)?;
            self.core.mirror = Default::default();
        }

        if resized {
            state.drop_gpu_targets();
        }

        if resized || abandoned {
            self.propagation.clear();
            self.caches.clear();
            state.dirty.add(state.drawn_area());
        }

        Ok(())
    }
}
