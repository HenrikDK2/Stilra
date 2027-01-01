//! Feeds the planner from the scene and records each change of plan in the trace.
pub mod api;
pub use api::PlanesSceneState;

use wm_anim::preview::AnimationPreviewState as _;
use wm_commit::hints::HintsSurfaceOps as _;
use wm_commit_dmabuf::scanout::DmabufScanoutStateOps as _;
use wm_kms_scanout::planes::{Cursor, Format, Layer, MAX_OVERLAYS, Primary};
use wm_links::contracts::SessionSystemBellState as _;
use wm_ops_base::idle::veil::IdleVeilState as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_scene::fill::FillState as _;
use wm_state::{State, Surface};
use wm_trace_model::Event;

use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_buffer::representation::ChromaLocation;
use wm_core_api::layout::Rect;

/// The pointer image every backend shows, as an AR24 plane buffer.
const CURSOR_FORMAT: Format = Format::linear(b"AR24");

fn shm_format(alpha: bool, ten_bit: bool) -> Format {
    let fourcc = match (alpha, ten_bit) {
        (false, false) => b"XR24",
        (true, false) => b"AR24",
        (false, true) => b"XR30",
        (true, true) => b"AR30",
    };

    Format::linear(fourcc)
}

/// A plane buffer's format and what showing it takes.
struct BufferLayout {
    format: Format,
    convert: bool,
    dmabuf: bool,
    video: Option<wm_kms_scanout::planes::VideoColor>,
}

/// The buffer layout and conversion the plane must preserve.
fn buffer_format(surface: &Surface) -> BufferLayout {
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

            let video = surface
                .current_key(image)
                .filter(|key| {
                    matches!(&image.format, b"NV12" | b"P010")
                        && matches!(key.location, None | Some(ChromaLocation::Type0))
                })
                .map(|key| (key.coefficients, key.range));
            let convert =
                image.inverted || image.half_float() || image.yuv.is_some() && video.is_none();
            BufferLayout {
                format,
                convert,
                dmabuf: true,
                video,
            }
        }
        None => BufferLayout {
            format: shm_format(surface.image.alpha, surface.image.ten_bit),
            convert: false,
            dmabuf: false,
            video: None,
        },
    }
}

impl PlanesSceneState for State {
    fn plane_cursor(&self) -> Cursor {
        let image = self.pointer.cursor.image();
        let (x, y) = self.pointer.hover.position;
        let position = Rect::new(x as i32, y as i32, image.width as i32, image.height as i32);
        Cursor {
            rect: wm_core_api::sprite::sprite_rect(position, image),
            format: CURSOR_FORMAT,
        }
    }

    fn plane_layer(
        &self,
        surface: &Surface,
        bounds: Rect,
        reaches: impl Fn(&Self, &Surface) -> bool,
    ) -> Layer {
        let image = wm_render::image_rect(surface);
        let rect = image.clip(bounds);
        let BufferLayout {
            format,
            convert,
            dmabuf,
            video: yuv,
        } = buffer_format(surface);

        let output_ten_bit = self.render.output_color.is_some();
        let color_matches = self.render.sdr_output.is_none()
            && self
                .render
                .output_color
                .as_ref()
                .is_none_or(|output| !output.needs_icc_pass())
            && (yuv.is_some() || surface.image.ten_bit == output_ten_bit)
            && reaches(self, surface);

        Layer {
            yuv,
            id: surface.id,
            rect,
            source: (rect.w, rect.h),
            format,
            opaque: wm_render::visibility::opaque_image(surface, image),
            plain: color_matches
                && !convert
                && surface.scaling.placement.is_none()
                && surface.full_opacity()
                && surface.material.effects == Default::default()
                && !surface.decoration.border
                && !wm_render::uses_rounded_outline(surface)
                && surface.visual.is_none()
                && (yuv.is_some() || surface.hints.representation.is_none()),
            dmabuf,
        }
    }

    fn plan_planes(&mut self, reaches: impl Fn(&Self, &Surface) -> bool) {
        let Some(mut planner) = self.direct.planes.take() else {
            return;
        };

        let bounds = self.drawn_area();
        let scene = wm_scene::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds,
            background: self.desktop_pixel(),
        };

        let mut previous_overlays = [None; MAX_OVERLAYS];
        if let Some(plan) = planner.current() {
            for (slot, overlay) in previous_overlays
                .iter_mut()
                .zip(plan.overlays.into_iter().flatten())
            {
                *slot = planner
                    .layer(overlay.surface)
                    .map(|layer| (layer.id, layer.rect));
            }
        }

        let layers = planner.begin();

        let highlight = self.tile_preview_bounds();
        let split = highlight.is_some();

        for stage in -2..=3 + i8::from(split) {
            if stage == 1
                && let Some(highlight) = highlight
            {
                layers.push(Layer {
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
                if !surface.mapped || surface.rect.is_none() || !self.reaches_drawn(surface) {
                    continue;
                }

                let mut layer = self.plane_layer(surface, bounds, &reaches);

                // Effects and animations paint outside the image; borders and rounded
                // corners alter the tile and cannot be bypassed by an overlay plane.
                if !surface.full_opacity()
                    || surface.material.effects != Default::default()
                    || surface.visual.is_some()
                {
                    layer.rect = bounds;
                    layer.opaque = false;
                } else if surface.decoration.border || wm_render::uses_rounded_outline(surface) {
                    layer.opaque = false;
                }

                layers.push(layer);
            }
        }

        // The banner, bell flash, veil, ghosts, and scene overlays compose above every window.
        if self.overlays.banner.is_some()
            || self.bell_flash_rect().is_some()
            || self.veil_active()
            || self.render.anim.scene_overlay()
            || !self.render.anim.ghosts.is_empty()
        {
            layers.push(Layer {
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

        if let Some(next) = planner.finish(
            bounds,
            self.plane_cursor(),
            self.pointer.cursor.generation(),
        ) {
            for (id, rect) in previous_overlays.into_iter().flatten() {
                if !next
                    .overlays
                    .iter()
                    .flatten()
                    .any(|overlay| overlay.surface == id)
                {
                    self.dirty.add(rect);
                }
            }

            self.trace.push(Event::Planes(next));
        }

        self.update_surface_feedback(&planner);
        self.direct.planes = Some(planner);
    }

    fn primary_allows(&self, id: u32) -> bool {
        self.direct.planes.as_ref().is_none_or(|planner| {
            planner
                .current()
                .is_some_and(|plan| plan.primary == Primary::Scanout(id))
        })
    }
}
