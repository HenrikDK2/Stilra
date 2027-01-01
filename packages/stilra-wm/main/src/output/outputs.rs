//! The output list lives in `wm-output`; re-exported so `crate::state::Output`
//! and `outputs::*` paths keep working. Here: the `State` side (adding,
//! tracing, hit-testing, moving windows across outputs).

use crate::user_data::Data;
use stilra_scale::Transform;
use wayland_server::Resource;
use wayland_server::protocol::wl_output::WlOutput;
pub use wm_output::outputs::*;

/// Output id carried by a `wl_output` object; 0 for foreign objects.
pub(crate) fn output_id(object: &WlOutput) -> u32 {
    object.data::<Data<u32>>().map(|d| d.0).unwrap_or(0)
}

/// Adds `count` outputs the size of the primary output right of it.
/// Startup only: their globals are registered with the first one.
pub fn add_outputs(state: &mut crate::state::State, count: usize) {
    if count == 0 {
        return;
    }

    let primary = &state.outputs[0];
    let (w, h) = primary.native_size();
    let refresh = primary.refresh_mhz;

    for _ in 0..count {
        let id = state
            .outputs
            .iter()
            .map(|output| output.id)
            .max()
            .unwrap_or(0)
            + 1;
        let mut output = Output::new(id, w, h);
        output.refresh_mhz = refresh;
        state.outputs.push(output);
    }
}

/// The log records of the output configuration.
pub(crate) fn log_outputs(state: &crate::state::State) {
    stilra_log::info!(
        "output",
        count = state.outputs.len(),
        "output configuration"
    );

    for output in &state.outputs {
        let (width, height) = output.native_size();
        stilra_log::info!(
            "output",
            name = output.name,
            width = width,
            height = height,
            refresh_mhz = output.refresh_mhz,
            scale_120 = output.scale.units_120(),
            hdr = output.hdr || state.render.output_color.is_some(),
            "output ready"
        );
    }
}

/// One trace line per output: canvas and logical rectangles and scale.
pub(super) fn trace_outputs(state: &mut crate::state::State) {
    log_outputs(state);

    for output in &state.outputs {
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
        state.trace.push(crate::trace::Event::Text(text.into()));

        if output.transform != Transform::Normal {
            let text = format!(
                "output-transform {} {}",
                output.name,
                output.transform.label()
            );
            state.trace.push(crate::trace::Event::Text(text.into()));
        }
    }
}

/// Index of the output whose canvas rectangle holds the point, else the
/// nearest one.
pub fn output_at(state: &crate::state::State, point: (f64, f64)) -> usize {
    index_at(&state.outputs, point)
}
