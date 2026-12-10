//! Feeds the planner from the scene and records each change of plan in the trace.
use super::{Cursor, Format, Layer, Plan, PlaneModel, Primary, Slot, plan};
use crate::{
    handlers::linux_dmabuf::Image,
    state::{State, Surface},
    trace::Event,
};

use wayland_server::Resource;
use wm_core::layout::Rect;

/// The pointer image every backend shows, as an AR24 plane buffer.
const CURSOR_FORMAT: Format = Format::linear(b"AR24");

pub(crate) struct Planner {
    model: PlaneModel,
    /// Per-frame scratch, kept so planning does not allocate.
    layers: Vec<Layer>,
    composed_above: Vec<Rect>,
    current: Option<Plan>,
    /// `Cursor::generation` the plan was made for: a bigger image leaves the plane.
    cursor_generation: u64,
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
            cursor_generation: 0,
            measure: stilra_sys::test_var!("WM_BENCH_COMPOSE").is_some(),
        })
    }

    /// Whether the cursor image changed since the last plan; a size change can move the
    /// cursor between its plane and composition.
    pub(crate) fn cursor_changed(&self, generation: u64) -> bool {
        self.cursor_generation != generation
    }

    /// Size of the cursor plane's buffers; `None` without a cursor plane.
    pub(crate) fn cursor_buffer_size(&self) -> Option<(i32, i32)> {
        self.model.cursor.as_ref().map(|caps| caps.max_size)
    }

    /// The plan traced last, if the planner ran.
    pub(crate) fn current(&self) -> Option<Plan> {
        self.current
    }

    /// The layer of surface `id` in the last plan.
    pub(crate) fn layer(&self, id: u32) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == id)
    }

    /// Never plan `format` on plane `slot` again; the next [`State::plan_planes`] replans.
    pub(crate) fn reject(&mut self, slot: Slot, format: Format) {
        if !self.model.rejected.contains(&(slot, format)) {
            self.model.rejected.push((slot, format));
        }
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

/// The buffer layout and conversion the plane must preserve.
fn buffer_format(surface: &Surface) -> (Format, bool, bool, Option<super::VideoColor>) {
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

            let video = image
                .current_key(surface)
                .filter(|key| {
                    matches!(&image.format, b"NV12" | b"P010")
                        && matches!(
                            key.location,
                            None | Some(
                                crate::handlers::color_representation::ChromaLocation::Type0
                            )
                        )
                })
                .map(|key| (key.coefficients, key.range));
            let convert = image.inverted || image.yuv.is_some() && video.is_none();
            (format, convert, true, video)
        }
        None => (
            shm_format(surface.alpha, surface.ten_bit),
            false,
            false,
            None,
        ),
    }
}

impl State {
    fn plane_layer(&self, surface: &Surface, bounds: Rect) -> Layer {
        let image = super::super::image_rect(surface);
        let rect = image.clip(bounds);
        let (format, convert, dmabuf, yuv) = buffer_format(surface);

        let output_ten_bit = self.render.output_color.is_some();
        let output_description = self
            .render
            .output_color
            .as_ref()
            .map(|output| output.description)
            .unwrap_or_default();
        let color_matches = self.render.sdr_output.is_none()
            && self
                .render
                .output_color
                .as_ref()
                .is_none_or(|output| !output.needs_icc_pass())
            && (yuv.is_some() || surface.ten_bit == output_ten_bit)
            && *self.surface_color(surface) == output_description;

        Layer {
            yuv,
            id: surface.id,
            rect,
            source: (rect.w, rect.h),
            format,
            opaque: super::super::visibility::opaque_image(surface, image),
            plain: color_matches
                && !convert
                && surface.scaling.placement.is_none()
                && surface.full_opacity()
                && surface.effects == Default::default()
                && (yuv.is_some() || surface.representation.is_none()),
            dmabuf,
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
            background: self.desktop_pixel(),
        };

        planner.layers.clear();

        let highlight = self.tile_preview_bounds();
        let split = highlight.is_some();

        for stage in -2..=3 + i8::from(split) {
            if stage == 1
                && let Some(highlight) = highlight
            {
                planner.layers.push(Layer {
                    yuv: None,
                    id: 0,
                    rect: highlight,
                    source: (highlight.w, highlight.h),
                    format: Format::linear(b"AR24"),
                    opaque: false,
                    plain: false,
                    dmabuf: false,
                });
            }

            for surface in scene.paint_stage(stage, split) {
                if !surface.mapped || surface.rect.is_none() {
                    continue;
                }

                let mut layer = self.plane_layer(surface, bounds);

                // Effects such as shadows paint outside the image; treat them as covering.
                if !surface.full_opacity() || surface.effects != Default::default() {
                    layer.rect = bounds;
                    layer.opaque = false;
                }

                planner.layers.push(layer);
            }
        }

        // The banner, bell flash, and veil are composed above every window.
        if self.banner.is_some()
            || self.bell_flash_rect().is_some()
            || self.veil_active()
            || self.render.anim.overview.visible()
        {
            planner.layers.push(Layer {
                yuv: None,
                id: 0,
                rect: bounds,
                source: (bounds.w, bounds.h),
                format: Format::linear(b"AR24"),
                opaque: false,
                plain: false,
                dmabuf: false,
            });
        }

        let image = self.cursor.image();
        let cursor = Cursor {
            rect: Rect::new(0, 0, image.width as i32, image.height as i32),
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

        planner.cursor_generation = self.cursor.generation();
        self.planes = Some(planner);
    }

    /// A new cursor image can move the cursor between its plane and composition:
    /// damage one pixel so the next frame replans (a no-op without the planner).
    pub(crate) fn cursor_image_changed(&mut self) {
        if self.planes.is_some() {
            self.dirty.add(Rect::new(0, 0, 1, 1));
        }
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
