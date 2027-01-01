//! Feeds the planner from the scene and records each change of plan in the trace.
use super::{Cursor, Format, Layer, MAX_OVERLAYS, Primary};
use crate::commit::dmabuf::scanout::DmabufScanoutStateOps as _;
use crate::commit::dmabuf::yuv::DmabufYuvSurfaceOps as _;
use crate::commit::hints::HintsSurfaceOps as _;
use crate::handlers::session::system_bell::SessionSystemBellState as _;
use crate::render::animation::preview::AnimationPreviewState as _;
use crate::render::direct::DirectState;
use crate::render::fill::FillState as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::session::idle::veil::IdleVeilState as _;
#[cfg(feature = "unit-tests")]
use crate::state::access::AccessState as _;
use crate::state::{State, Surface};
use crate::trace::Event;

use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_buffer::representation::ChromaLocation;
use wm_core::layout::Rect;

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

            let video = surface
                .current_key(image)
                .filter(|key| {
                    matches!(&image.format, b"NV12" | b"P010")
                        && matches!(key.location, None | Some(ChromaLocation::Type0))
                })
                .map(|key| (key.coefficients, key.range));
            let convert =
                image.inverted || image.half_float() || image.yuv.is_some() && video.is_none();
            (format, convert, true, video)
        }
        None => (
            shm_format(surface.image.alpha, surface.image.ten_bit),
            false,
            false,
            None,
        ),
    }
}

/// Planes scene behaviour of the compositor.
pub(crate) trait PlanesSceneState {
    fn plane_cursor(&self) -> Cursor;
    fn plane_layer(&self, surface: &Surface, bounds: Rect) -> Layer;
    /// Replans the output's planes from the current scene; traces each new plan.
    fn plan_planes(&mut self);
    /// A new cursor image can move the cursor between its plane and composition:
    /// damage one pixel so the next frame replans (a no-op without the planner).
    fn cursor_image_changed(&mut self);
    /// False when the plane planner runs and keeps surface `id` off the primary plane.
    fn primary_allows(&self, id: u32) -> bool;
}

impl PlanesSceneState for State {
    fn plane_cursor(&self) -> Cursor {
        let image = self.pointer.cursor.image();
        let (x, y) = self.pointer.hover.position;
        let position = Rect::new(x as i32, y as i32, image.width as i32, image.height as i32);
        Cursor {
            rect: wm_core::sprite::sprite_rect(position, image),
            format: CURSOR_FORMAT,
        }
    }

    fn plane_layer(&self, surface: &Surface, bounds: Rect) -> Layer {
        let image = super::super::image_rect(surface);
        let rect = image.clip(bounds);
        let (format, convert, dmabuf, yuv) = buffer_format(surface);

        let output_ten_bit = self.render.output_color.is_some();
        let color_matches = self.render.sdr_output.is_none()
            && self
                .render
                .output_color
                .as_ref()
                .is_none_or(|output| !output.needs_icc_pass())
            && (yuv.is_some() || surface.image.ten_bit == output_ten_bit)
            && self.color_reaches_output(surface);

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
                && surface.material.effects == Default::default()
                && !surface.decoration.border
                && !crate::render::uses_rounded_outline(surface)
                && surface.visual.is_none()
                && (yuv.is_some() || surface.hints.representation.is_none()),
            dmabuf,
        }
    }

    fn plan_planes(&mut self) {
        let Some(mut planner) = self.direct.planes.take() else {
            return;
        };

        let bounds = self.drawn_area();
        let scene = crate::effects::Scene {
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

                let mut layer = self.plane_layer(surface, bounds);

                // Effects and animations paint outside the image; borders and rounded
                // corners alter the tile and cannot be bypassed by an overlay plane.
                if !surface.full_opacity()
                    || surface.material.effects != Default::default()
                    || surface.visual.is_some()
                {
                    layer.rect = bounds;
                    layer.opaque = false;
                } else if surface.decoration.border || crate::render::uses_rounded_outline(surface)
                {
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

    fn cursor_image_changed(&mut self) {
        if self.direct.planes.is_some() {
            self.dirty.add(Rect::new(0, 0, 1, 1));
        }
    }

    fn primary_allows(&self, id: u32) -> bool {
        self.direct.planes.as_ref().is_none_or(|planner| {
            planner
                .current()
                .is_some_and(|plan| plan.primary == Primary::Scanout(id))
        })
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn bordered_and_animated_surfaces_are_not_plain_for_planes() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 4);
    let bounds = scene.state.bounds();
    scene.state.surfaces[idx].mapped = true;
    scene.state.surfaces[idx].rect = Some(Rect::new(0, 0, 100, 100));
    scene.state.surfaces[idx].image.w = 100;
    scene.state.surfaces[idx].image.h = 100;

    scene.state.surfaces[idx].decoration.border = true;
    assert!(
        !scene
            .state
            .plane_layer(&scene.state.surfaces[idx], bounds)
            .plain
    );

    scene.state.surfaces[idx].decoration.border = false;
    let rect = Rect::new(0, 0, 100, 100);
    scene.state.surfaces[idx].visual = Some(crate::animation::Visual {
        tile: rect,
        clip: None,
        base: rect,
        opacity: 100,
        stretch: false,
    });
    assert!(
        !scene
            .state
            .plane_layer(&scene.state.surfaces[idx], bounds)
            .plain
    );
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn overlay_retirement_repairs_outside_popup_damage_and_uses_actual_cursor_position() {
    use super::{CursorPath, PlaneModel, Planner};

    let mut scene = crate::testing::scene::Scene::new(1);
    let video = scene.surface(0, 4);
    let popup = scene.surface(0, 5);
    let state = &mut scene.state;
    let rect = Rect::new(80, 60, 60, 40);
    {
        let surface = &mut state.surfaces[video];
        surface.mapped = true;
        surface.rect = Some(rect);
        surface.image.w = rect.w;
        surface.image.h = rect.h;
        surface.image.alpha = false;
    }

    state.pointer.hover.position = (100., 80.);
    for (spec, path, overlays) in [
        ("default,cursor=off", CursorPath::Compose, 0),
        ("default", CursorPath::Plane, 1),
    ] {
        let model: PlaneModel = spec.parse().unwrap();
        state.direct.planes = Some(Planner::new(model));
        state.plan_planes();
        let plan = state.direct.planes.as_ref().unwrap().current().unwrap();
        assert_eq!(plan.cursor, path);
        assert_eq!(plan.overlays.into_iter().flatten().count(), overlays);
    }

    let trigger = Rect::new(90, 75, 4, 4);
    let surface = &mut state.surfaces[popup];
    surface.rect = Some(trigger);
    surface.mapped = true;
    surface.image.w = trigger.w;
    surface.image.h = trigger.h;
    surface.image.alpha = true;
    surface.order.layer = 1;

    state.dirty.clear();
    state.dirty.add(trigger);
    state.plan_planes();
    let plan = state.direct.planes.as_ref().unwrap().current().unwrap();
    assert!(plan.overlays.into_iter().all(|overlay| overlay.is_none()));
    assert!(state.dirty.iter().any(|damage| damage.clip(rect) == rect));
}
