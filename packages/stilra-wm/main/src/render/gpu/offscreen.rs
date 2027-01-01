use super::scene;
use crate::render::gpu::targets::GpuTargetState;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::State;
use std::io::Result;
use wm_state::GpuRenderer as Renderer;

/// Gpu offscreen behaviour of the renderer.
pub(super) trait GpuOffscreenRenderer {
    /// Gives the images the size of the monitor this frame is for. Client buffers stay.
    fn fit(&mut self, state: &mut State) -> Result<()>;
}

impl GpuOffscreenRenderer for Renderer {
    fn fit(&mut self, state: &mut State) -> Result<()> {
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
