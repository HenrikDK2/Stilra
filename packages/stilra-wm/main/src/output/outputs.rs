//! The output list lives in `wm-output`; re-exported so `crate::state::Output`
//! and `outputs::*` paths keep working. Here: the `State` side (adding,
//! tracing, hit-testing, moving windows across outputs).

use crate::{prelude::*, user_data::Data};
use stilra_scale::Transform;
use wayland_server::{Resource, protocol::wl_output::WlOutput};
pub use wm_output::outputs::*;

/// Output id carried by a `wl_output` object; 0 for foreign objects.
pub(crate) fn output_id(object: &WlOutput) -> u32 {
    object.data::<Data<u32>>().map(|d| d.0).unwrap_or(0)
}

/// Outputs behaviour of the compositor.
pub trait OutputsState {
    /// Adds `count` outputs the size of the primary output right of it.
    /// Startup only: their globals are registered with the first one.
    fn add_outputs(&mut self, count: usize);
    /// One trace line per output: canvas and logical rectangles and scale.
    fn trace_outputs(&mut self);
    /// Index of the output whose canvas rectangle holds the point, else the
    /// nearest one.
    fn output_at(&self, point: (f64, f64)) -> usize;
    /// A floating window dropped with its center on another output joins
    /// the workspace shown there.
    fn drop_on_output(&mut self, id: u32);
}

impl OutputsState for crate::state::State {
    fn add_outputs(&mut self, count: usize) {
        if count == 0 {
            return;
        }

        let primary = &self.outputs[0];
        let (w, h) = primary.native_size();
        let refresh = primary.refresh_mhz;

        for _ in 0..count {
            let id = self
                .outputs
                .iter()
                .map(|output| output.id)
                .max()
                .unwrap_or(0)
                + 1;
            let mut output = Output::new(id, w, h);
            output.refresh_mhz = refresh;
            self.outputs.push(output);
        }
    }

    fn trace_outputs(&mut self) {
        crate::diagnostics::outputs(self);

        for output in &self.outputs {
            let canvas = output.canvas;
            let (x, y) = output.position;
            let text = format!(
                "output {} canvas {},{} {}x{} logical {x},{y} scale {}",
                output.name,
                canvas.x,
                canvas.y,
                canvas.w,
                canvas.h,
                output.scale.label(),
            );
            self.trace.push(crate::trace::Event::Text(text.into()));

            if output.transform != Transform::Normal {
                let text = format!(
                    "output-transform {} {}",
                    output.name,
                    output.transform.label()
                );
                self.trace.push(crate::trace::Event::Text(text.into()));
            }
        }
    }

    #[inline]
    fn output_at(&self, point: (f64, f64)) -> usize {
        index_at(&self.outputs, point)
    }

    fn drop_on_output(&mut self, id: u32) {
        if self.outputs.len() < 2 {
            return;
        }

        let Some(rect) = self.model.rect(id) else {
            return;
        };

        let center = (
            f64::from(rect.x + rect.w / 2),
            f64::from(rect.y + rect.h / 2),
        );
        let target = self.output_at(center);

        if self.model.window_monitor(id) == Some(target) || !self.model.floating(id) {
            return;
        }

        self.model.adopt(id, target);
        let text = format!("output-move {id} {}", self.outputs[target].name);
        self.trace.push(crate::trace::Event::Text(text.into()));
        self.arrange();
    }
}
