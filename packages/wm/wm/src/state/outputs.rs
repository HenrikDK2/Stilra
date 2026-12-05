//! The output list: where each output sits in the canvas (the compositor
//! frame, physical pixels) and in the global logical space clients see.
//! Design: `docs/design/multi-output.md`.

use crate::scale::Scale;
use wayland_server::backend::GlobalId;
use wm_core::layout::Rect;

/// One output (monitor, headless head or nested host window).
pub struct Output {
    /// Stable id; the data of this output's `wl_output` global and objects.
    pub id: u32,
    /// Connector-style name sent as `wl_output.name` and `xdg_output.name`.
    pub name: String,
    /// Physical rectangle inside the canvas.
    pub canvas: Rect,
    /// Top-left corner in the global logical space.
    pub position: (i32, i32),
    pub scale: Scale,
    pub refresh_mhz: i32,
    /// The `wl_output` global, once registered.
    pub global: Option<GlobalId>,
}

impl Output {
    /// Output `id` of `w` x `h` physical pixels at the canvas origin, named `WM-<id>`.
    pub fn new(id: u32, w: i32, h: i32) -> Self {
        Self {
            id,
            name: format!("WM-{id}"),
            canvas: Rect::new(0, 0, w, h),
            position: (0, 0),
            scale: Scale::ONE,
            refresh_mhz: 60_000,
            global: None,
        }
    }

    /// Size in logical units.
    pub fn logical_size(&self) -> (i32, i32) {
        self.scale.size_to_logical((self.canvas.w, self.canvas.h))
    }
}

/// Places `outputs` in the canvas left to right in order of logical position
/// (x, then y), top aligned, and returns the canvas size.
pub fn pack(outputs: &mut [Output]) -> (i32, i32) {
    let mut order: Vec<usize> = (0..outputs.len()).collect();
    order.sort_by_key(|&i| (outputs[i].position.0, outputs[i].position.1));

    let mut x = 0;
    let mut height = 0;

    for i in order {
        let canvas = &mut outputs[i].canvas;
        canvas.x = x;
        canvas.y = 0;
        x += canvas.w;
        height = height.max(canvas.h);
    }

    (x, height)
}

/// Places outputs without a configured position right of each other, in
/// list order, top aligned at logical y 0.
pub fn place_in_row(outputs: &mut [Output]) {
    let mut x = 0;

    for output in outputs {
        output.position = (x, 0);
        x += output.logical_size().0;
    }
}

impl super::State {
    /// Adds `count` outputs the size of the primary output right of it.
    /// Startup only: their globals are registered with the first one.
    pub fn add_outputs(&mut self, count: usize) {
        if count == 0 {
            return;
        }

        let primary = &self.outputs[0];
        let (w, h, refresh) = (primary.canvas.w, primary.canvas.h, primary.refresh_mhz);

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

        self.repack_outputs();
        self.trace_outputs();
        self.outputs_changed();
    }

    /// One trace line per output: canvas and logical rectangles and scale.
    pub(super) fn trace_outputs(&mut self) {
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
        }
    }

    /// Index of the output whose canvas rectangle holds the point, else the
    /// nearest one.
    pub fn output_at(&self, (x, y): (f64, f64)) -> usize {
        let distance = |output: &Output| {
            let r = output.canvas;
            let dx = (f64::from(r.x) - x)
                .max(x - f64::from(r.x + r.w - 1))
                .max(0.);
            let dy = (f64::from(r.y) - y)
                .max(y - f64::from(r.y + r.h - 1))
                .max(0.);
            dx * dx + dy * dy
        };

        (0..self.outputs.len())
            .min_by(|&a, &b| distance(&self.outputs[a]).total_cmp(&distance(&self.outputs[b])))
            .unwrap_or(0)
    }

    /// A floating window dropped with its center on another output joins
    /// the workspace shown there.
    pub(crate) fn drop_on_output(&mut self, id: u32) {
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
