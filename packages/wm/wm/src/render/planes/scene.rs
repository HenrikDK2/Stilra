//! Feeds the planner from the scene and records each change of plan in the trace.
use super::{Cursor, Format, Layer, Plan, PlaneModel, Primary, plan};
use crate::{
    handlers::linux_dmabuf::Image,
    state::{State, Surface},
    trace::Event,
};

use wayland_server::Resource;
use wm_core::layout::Rect;

/// The pointer sprite every backend shows: a 64x64 AR24 image.
const CURSOR_FORMAT: Format = Format::linear(b"AR24");
const CURSOR_SIZE: i32 = 64;

pub(crate) struct Planner {
    model: PlaneModel,
    /// Per-frame scratch, kept so planning does not allocate.
    layers: Vec<Layer>,
    composed_above: Vec<Rect>,
    current: Option<Plan>,
    /// Trace planner time per frame (`WM_BENCH_COMPOSE`).
    measure: bool,
}

impl Planner {
    pub(crate) fn new(model: PlaneModel) -> Box<Self> {
        Box::new(Self {
            model,
            layers: Vec::new(),
            composed_above: Vec::new(),
            current: None,
            measure: std::env::var_os("WM_BENCH_COMPOSE").is_some(),
        })
    }
}

fn shm_format(alpha: bool, ten_bit: bool) -> Format {
    let fourcc = match (alpha, ten_bit) {
        (false, false) => b"XR24",
        (true, false) => b"AR24",
        (false, true) => b"XR30",
        (true, true) => b"AR30",
    };

    Format::linear(fourcc)
}

fn buffer_format(surface: &Surface) -> (Format, bool) {
    let image = surface
        .dma
        .current
        .as_ref()
        .and_then(|buffer| buffer.data::<Image>());

    match image {
        Some(image) => {
            let format = Format {
                fourcc: image.format,
                modifier: image.modifier,
            };

            (format, image.inverted)
        }
        None => (shm_format(surface.alpha, surface.ten_bit), false),
    }
}

impl State {
    fn plane_layer(&self, surface: &Surface, bounds: Rect) -> Layer {
        let image = super::super::image_rect(surface);
        let rect = image.clip(bounds);
        let (format, inverted) = buffer_format(surface);

        let output_ten_bit = self.output_color.is_some();
        let output_description = self
            .output_color
            .as_ref()
            .map(|output| output.description)
            .unwrap_or_default();
        let color_matches =
            surface.ten_bit == output_ten_bit && *self.surface_color(surface) == output_description;

        Layer {
            id: surface.id,
            rect,
            source: (rect.w, rect.h),
            format,
            opaque: super::super::visibility::opaque_image(surface, image),
            plain: color_matches
                && !inverted
                && surface.effects == Default::default()
                && surface.representation.is_none(),
        }
    }

    /// Replans the output's planes from the current scene; traces each new plan.
    pub(crate) fn plan_planes(&mut self) {
        let Some(mut planner) = self.planes.take() else {
            return;
        };

        let start = planner.measure.then(stilra_sys::time::monotonic_ns);
        let bounds = self.bounds();
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds,
            pixel_pool: self.pixel_pool.as_ref(),
        };

        planner.layers.clear();

        for surface in scene.ordered() {
            if !surface.mapped || surface.rect.is_none() {
                continue;
            }

            let mut layer = self.plane_layer(surface, bounds);

            // Effects such as shadows paint outside the image; treat them as covering.
            if surface.effects != Default::default() {
                layer.rect = bounds;
                layer.opaque = false;
            }

            planner.layers.push(layer);
        }

        // The banner is composed above every window.
        if self.banner.is_some() {
            planner.layers.push(Layer {
                id: 0,
                rect: bounds,
                source: (bounds.w, bounds.h),
                format: Format::linear(b"AR24"),
                opaque: false,
                plain: false,
            });
        }

        let cursor = Cursor {
            rect: Rect::new(0, 0, CURSOR_SIZE, CURSOR_SIZE),
            format: CURSOR_FORMAT,
        };

        let next = plan(
            &planner.model,
            bounds,
            &planner.layers,
            Some(cursor),
            &mut planner.composed_above,
        );

        if planner.current != Some(next) {
            self.trace.push(Event::Planes(next));
            planner.current = Some(next);
        }

        if let Some(start) = start {
            let elapsed = stilra_sys::time::monotonic_ns() - start;
            self.trace.push(Event::Number("planes-ns", elapsed));
        }

        self.planes = Some(planner);
    }

    /// False when the plane planner runs and keeps surface `id` off the primary plane.
    pub(crate) fn primary_allows(&self, id: u32) -> bool {
        self.planes.as_ref().is_none_or(|planner| {
            planner
                .current
                .is_some_and(|plan| plan.primary == Primary::Scanout(id))
        })
    }
}
