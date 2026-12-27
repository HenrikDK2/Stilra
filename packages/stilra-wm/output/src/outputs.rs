//! The output list: where each output sits in the canvas (the compositor
//! frame, physical pixels) and in the global logical space clients see.
//! See Outputs in `docs/usage/display.md`.

use crate::scale::Scale;
use stilra_scale::Transform;
use wayland_backend::server::GlobalId;
use wm_core_api::layout::Rect;
use wm_settings::config::{NamedOutput, monitor_settings};

/// One output (monitor, headless head).
pub struct Output {
    /// Stable id; the data of this output's `wl_output` global and objects. A monitor
    /// keeps it while it is away, and ids grow in the order monitors first connected.
    pub id: u32,
    /// Connector-style name sent as `wl_output.name` and `xdg_output.name`.
    pub name: String,
    /// Make, model and serial, as `output "..."` names the monitor; empty without EDID.
    pub description: String,
    /// The monitor is plugged in. One turned off in the config still is.
    pub connected: bool,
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
    pub headless_deadline_ns: u64,
    pub hdr: bool,
    /// The `wl_output` global, once registered.
    pub global: Option<GlobalId>,
}

/// Whether `connector` leads to the panel built into a laptop.
pub fn built_in(connector: &str) -> bool {
    ["eDP-", "LVDS-", "DSI-"]
        .iter()
        .any(|kind| connector.starts_with(kind))
}

impl Output {
    /// Output `id` of `w` x `h` physical pixels at the canvas origin, named `WM-<id>`.
    pub fn new(id: u32, w: i32, h: i32) -> Self {
        Self {
            id,
            name: format!("WM-{id}"),
            description: format!("Stilra Virtual WM-{id}"),
            connected: true,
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

    /// `wl_output.description`: make, model and serial, or the connector without them.
    pub fn public_description(&self) -> &str {
        if self.description.is_empty() {
            &self.name
        } else {
            &self.description
        }
    }

    /// The settings of the config blocks that name this output or its connector.
    pub fn settings(&self, named: &[NamedOutput]) -> Option<NamedOutput> {
        monitor_settings(named, &self.name, &self.description)
    }

    /// The panel built into a laptop.
    fn internal(&self) -> bool {
        built_in(&self.name)
    }

    pub fn native_size(&self) -> (i32, i32) {
        self.transform.size((self.canvas.w, self.canvas.h))
    }

    pub fn refresh_period_ns(&self) -> u64 {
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

    /// Pointer coordinates keep the last logical unit continuous all the way
    /// to the physical edge, even if fractional scaling rounded the extent.
    pub fn pointer_logical(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let factor = self.scale.factor();
        let axis = |point: f64, start: i32, pixels: i32, units: i32| {
            let at = point - f64::from(start);
            let last = f64::from(units.saturating_sub(1));
            let edge = last * factor;
            if at < edge || f64::from(pixels) <= edge {
                at / factor
            } else {
                last + (at - edge) / (f64::from(pixels) - edge)
            }
        };
        let canvas = self.canvas;
        let (width, height) = self.logical_size();
        (
            f64::from(self.position.0) + axis(x, canvas.x, canvas.w, width),
            f64::from(self.position.1) + axis(y, canvas.y, canvas.h, height),
        )
    }

    /// Keep subpixels inside a display. Outside it, land on the edge pixel.
    pub fn to_canvas_inside(&self, point: (f64, f64)) -> (f64, f64) {
        let factor = self.scale.factor();
        let axis = |at: f64, start: i32, pixels: i32, units: i32| {
            let min = f64::from(start);
            let end = min + f64::from(pixels);
            if pixels <= 0 || units <= 0 || at.is_nan() || at <= 0. {
                return min;
            }

            if at >= f64::from(units) {
                return end - 1.;
            }

            let last = f64::from(units - 1);
            let edge = last * factor;
            let position = if at <= last {
                min + at * factor
            } else {
                min + edge + (at - last) * (f64::from(pixels) - edge)
            };
            position.min(end.next_down())
        };
        let canvas = self.canvas;
        let (width, height) = self.logical_size();
        (
            axis(
                point.0 - f64::from(self.position.0),
                canvas.x,
                canvas.w,
                width,
            ),
            axis(
                point.1 - f64::from(self.position.1),
                canvas.y,
                canvas.h,
                height,
            ),
        )
    }
}

/// Index of the primary output: the one with `primary = yes`, else a built-in panel, else
/// the one that connected first.
pub fn primary(outputs: &[Output], named: &[NamedOutput]) -> usize {
    let chosen = |output: &Output| output.settings(named).is_some_and(|o| o.primary);

    (0..outputs.len())
        .min_by_key(|&i| {
            let output = &outputs[i];
            (!chosen(output), !output.internal(), output.id)
        })
        .unwrap_or(0)
}

/// Index of the output that a touchscreen or tablet covers: the one its rule names by
/// connector or description, else a built-in panel, else the one that connected first.
pub fn touched(outputs: &[Output], named: Option<&str>) -> usize {
    let named = named.and_then(|name| {
        outputs
            .iter()
            .position(|output| output.name == name || output.description == name)
    });

    named.unwrap_or_else(|| primary(outputs, &[]))
}

/// Index of the output whose canvas rectangle holds the point, else the
/// nearest one.
pub fn index_at(outputs: &[Output], point: (f64, f64)) -> usize {
    nearest(outputs, |output| output.canvas, point)
}

fn nearest(outputs: &[Output], area: impl Fn(&Output) -> Rect, (x, y): (f64, f64)) -> usize {
    let mut best = f64::INFINITY;
    let mut nearest = 0;
    for (index, output) in outputs.iter().enumerate() {
        let r = area(output);
        if r.w <= 0 || r.h <= 0 {
            continue;
        }

        let dx = x - f64::from(r.x);
        let dy = y - f64::from(r.y);
        if (0.0..f64::from(r.w)).contains(&dx) && (0.0..f64::from(r.h)).contains(&dy) {
            return index;
        }

        let dx = (-dx).max(dx - f64::from(r.w - 1)).max(0.);
        let dy = (-dy).max(dy - f64::from(r.h - 1)).max(0.);
        let distance = dx * dx + dy * dy;
        if distance < best {
            best = distance;
            nearest = index;
        }
    }

    nearest
}

/// Like [`index_at`] for a point in the global logical space.
pub fn index_at_logical(outputs: &[Output], point: (f64, f64)) -> usize {
    nearest(outputs, Output::logical_rect, point)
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
    // perf-ok: stable order matters (equal positions keep config order)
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
/// output before them in list order, top aligned at logical y 0. One that would cover
/// another goes to the right of all, so that the pointer reaches each of them.
pub fn place_in_row(outputs: &mut [Output]) {
    let mut x = 0;

    for output in outputs.iter_mut() {
        output.position = output.configured_position.unwrap_or((x, 0));
        x = x.max(output.position.0 + output.logical_size().0);
    }

    let mut order: Vec<usize> = (0..outputs.len()).collect();
    // perf-ok: stable order matters (positions the user chose settle first, in list order)
    order.sort_by_key(|&i| outputs[i].configured_position.is_none());
    let mut settled: Vec<Rect> = Vec::with_capacity(outputs.len());

    for i in order {
        let rect = outputs[i].logical_rect();

        if settled.iter().any(|other| !other.clip(rect).is_empty()) {
            let right = settled.iter().map(|other| other.x + other.w).max();
            outputs[i].position = (right.unwrap_or(0), 0);
        }

        settled.push(outputs[i].logical_rect());
    }
}

#[cfg(test)]
mod tests;
