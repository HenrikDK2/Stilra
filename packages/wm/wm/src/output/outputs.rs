//! The output list: where each output sits in the canvas (the compositor
//! frame, physical pixels) and in the global logical space clients see.
//! See Outputs in `docs/behavior/behavior-display.md`.

use crate::scale::Scale;
use stilra_scale::Transform;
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
    /// `output NAME { position }`; `None` places it right of the previous output.
    pub configured_position: Option<(i32, i32)>,
    pub scale: Scale,
    /// Native panel coordinates to the upright composition canvas.
    pub transform: Transform,
    pub refresh_mhz: i32,
    /// Next callback deadline for this headless output, zero when parked.
    pub(crate) headless_deadline_ns: u64,
    pub hdr: bool,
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
            configured_position: None,
            scale: Scale::ONE,
            transform: Transform::Normal,
            refresh_mhz: 60_000,
            headless_deadline_ns: 0,
            hdr: false,
            global: None,
        }
    }

    pub fn native_size(&self) -> (i32, i32) {
        self.transform.size((self.canvas.w, self.canvas.h))
    }

    pub(crate) fn refresh_period_ns(&self) -> u64 {
        1_000_000_000_000 / self.refresh_mhz.max(1) as u64
    }

    pub fn set_native_size(&mut self, size: (i32, i32)) {
        (self.canvas.w, self.canvas.h) = self.transform.size(size);
    }

    pub fn set_transform(&mut self, transform: Transform) {
        let size = self.native_size();
        self.transform = transform;
        self.set_native_size(size);
    }

    /// Native output-local input coordinates to upright canvas coordinates.
    pub fn native_to_canvas(&self, point: (f64, f64)) -> (f64, f64) {
        let (width, height) = self.native_size();
        let (x, y) = self
            .transform
            .point(point, (f64::from(width - 1), f64::from(height - 1)));

        (x + f64::from(self.canvas.x), y + f64::from(self.canvas.y))
    }

    /// Size in logical units.
    pub fn logical_size(&self) -> (i32, i32) {
        self.scale.size_to_logical((self.canvas.w, self.canvas.h))
    }

    /// Rectangle in the global logical space.
    pub fn logical_rect(&self) -> Rect {
        let (w, h) = self.logical_size();
        Rect::new(self.position.0, self.position.1, w, h)
    }

    /// Canvas point to global logical space.
    pub fn to_logical(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let factor = self.scale.factor();
        let logical_x = f64::from(self.position.0) + (x - f64::from(self.canvas.x)) / factor;
        let logical_y = f64::from(self.position.1) + (y - f64::from(self.canvas.y)) / factor;

        (logical_x, logical_y)
    }

    /// Global logical point to canvas through this output's mapping; points
    /// outside it land outside its canvas rectangle.
    pub fn to_canvas(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let factor = self.scale.factor();
        let canvas_x = f64::from(self.canvas.x) + (x - f64::from(self.position.0)) * factor;
        let canvas_y = f64::from(self.canvas.y) + (y - f64::from(self.position.1)) * factor;

        (canvas_x, canvas_y)
    }

    /// Global logical point to canvas, clamped into this output.
    pub fn to_canvas_inside(&self, point: (f64, f64)) -> (f64, f64) {
        let (x, y) = self.to_canvas(point);
        let r = self.canvas;

        (
            x.clamp(f64::from(r.x), f64::from(r.x + r.w) - 1.),
            y.clamp(f64::from(r.y), f64::from(r.y + r.h) - 1.),
        )
    }
}

/// Index of the output whose canvas rectangle holds the point, else the
/// nearest one.
pub fn index_at(outputs: &[Output], (x, y): (f64, f64)) -> usize {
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

    (0..outputs.len())
        .min_by(|&a, &b| distance(&outputs[a]).total_cmp(&distance(&outputs[b])))
        .unwrap_or(0)
}

/// Index of the output `rect` (canvas) overlaps most; `None` when it
/// overlaps none.
pub fn most_overlap(outputs: &[Output], rect: Rect) -> Option<usize> {
    let area = |index: &usize| {
        let overlap = outputs[*index].canvas.clip(rect);
        i64::from(overlap.w.max(0)) * i64::from(overlap.h.max(0))
    };

    (0..outputs.len())
        .filter(|index| area(index) > 0)
        .max_by_key(|index| (area(index), std::cmp::Reverse(*index)))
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

/// Places outputs at their configured position; the others right of every
/// output before them in list order, top aligned at logical y 0.
pub fn place_in_row(outputs: &mut [Output]) {
    let mut x = 0;

    for output in outputs {
        output.position = output.configured_position.unwrap_or((x, 0));
        x = x.max(output.position.0 + output.logical_size().0);
    }
}

impl crate::state::State {
    /// Adds `count` outputs the size of the primary output right of it.
    /// Startup only: their globals are registered with the first one.
    pub fn add_outputs(&mut self, count: usize) {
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

    /// One trace line per output: canvas and logical rectangles and scale.
    pub(super) fn trace_outputs(&mut self) {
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

    /// Index of the output whose canvas rectangle holds the point, else the
    /// nearest one.
    pub fn output_at(&self, point: (f64, f64)) -> usize {
        index_at(&self.outputs, point)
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
