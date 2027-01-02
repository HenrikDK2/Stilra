mod desktop;
use desktop::{blur_spec, build, paint_desktop};
use wm_render::overview::chrome::OverviewChromeState as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_window::overview::OverviewState as _;
mod cards;

use super::effects;
use super::scene;
use cards::paint_workspace;
use wm_gpu::area;
use wm_gpu::visible;
use wm_gpu_model::blur::Backdrops;

use wm_scene::effects::Grid;
use wm_state::State;
use wm_state::anim::overview::SCRIM;
use wm_state::anim::overview::blur_mix;
use wm_window::overview::scene::Scene;

use std::io::Result;
use stilra_sys_vulkan_canvas::{BlurSpec, Blurred, Canvas, LayerImage, Paint, Uploads};
use wm_core_api::layout::Rect;

pub const CHROME_TEXTURE: u32 = u32::MAX - 4;

/// Ids of the layers kept from frame to frame.
const DESKTOP: u32 = 0;
const FROST: u32 = 1;

pub use wm_gpu_model::overview::{Kept, Overview, PreviewLayout};

/// The kept layers of `Overview`, driven from `State`.
pub trait OverviewLayers {
    /// Before the damage of a frame is final: decides whether it draws on kept layers, and
    /// widens the damage when it does not.
    fn plan(&mut self, state: &mut State, canvas: &Canvas);
    fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()>;
    /// The desktop and its blur, kept for the next frame unless a workspace fades out.
    fn layers(
        &mut self,
        state: &State,
        desktop: &Scene<'_>,
        uploads: &mut Uploads<'_>,
        backdrops: &Backdrops,
        bounds: Rect,
    ) -> Result<DesktopLayers>;
}

impl OverviewLayers for Overview {
    fn plan(&mut self, state: &mut State, canvas: &Canvas) {
        let overview = &state.render.anim.overview;
        let usable = state.draws_overview()
            && !state.dirty.changes_scene()
            && !state.capture.reads_frame()
            && overview.outgoing().is_none()
            && canvas.keeps_layer(DESKTOP);

        let area = state.overview_area();
        let here = area.clip(state.drawn_area()) == area;
        let hdr_params = super::hdr_scene::params_key(state);
        self.kept = self
            .kept
            .filter(|kept| usable && here && kept.bounds == area && kept.hdr_params == hdr_params);
        if self.kept.is_none() {
            self.previews = None;
        }

        state.place_overview(self.kept.is_some());
    }

    fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
        if !state.render.anim.overview.visible() || state.session.lock.locked() {
            return Ok(());
        }

        if let Some((rect, pixels, generation)) = state.render.anim.overview.pixels() {
            let fresh = uploads.texture(CHROME_TEXTURE, rect.w as u32, rect.h as u32, true)?;

            if fresh || self.chrome != generation {
                uploads.write(
                    CHROME_TEXTURE,
                    area(Rect::new(0, 0, rect.w, rect.h)),
                    pixels,
                    &[],
                )?;
                self.chrome = generation;
            }
        }

        Ok(())
    }
    fn layers(
        &mut self,
        state: &State,
        desktop: &Scene<'_>,
        uploads: &mut Uploads<'_>,
        backdrops: &Backdrops,
        bounds: Rect,
    ) -> Result<DesktopLayers> {
        let amount = state.render.anim.overview.amount();
        let spec = blur_spec(amount);
        let kept = self.kept.take();

        let image = match kept.and_then(|_| uploads.kept_layer(DESKTOP, area(bounds))) {
            Some(image) => image,
            None => paint_desktop(state, desktop, uploads, backdrops, bounds)?,
        };
        let frost = match kept
            .filter(|kept| kept.amount == amount)
            .and_then(|_| uploads.kept_blur(FROST, area(bounds), spec))
        {
            Some(frost) => frost,
            None => {
                uploads.release_kept(|id| id != FROST);
                uploads.blur(&image, area(bounds), spec)?
            }
        };

        if desktop.outgoing().is_none() && !state.capture.reads_frame() {
            uploads.keep_layer(DESKTOP, &image);
            uploads.keep_blur(FROST, &frost);
            self.kept = Some(Kept {
                bounds,
                amount,
                hdr_params: super::hdr_scene::params_key(state),
            });
        }

        Ok(DesktopLayers {
            bounds,
            image,
            frost,
        })
    }
}

pub struct DesktopLayers {
    bounds: Rect,
    image: LayerImage,
    frost: Blurred,
}

pub struct Frame {
    frost: Option<(Rect, Blurred)>,
    transition: Option<(Rect, LayerImage)>,
    cards: Option<(Rect, LayerImage)>,
    amount: f32,
}

pub fn prepare(
    state: &State,
    uploads: &mut Uploads<'_>,
    backdrops: &Backdrops,
    readback: Option<Rect>,
    overview: &mut Overview,
) -> Result<Frame> {
    let amount = state.render.anim.overview.amount();
    let desktop = Scene::from_state(state, effects::scene(state));
    let empty = Frame {
        frost: None,
        transition: None,
        cards: None,
        amount,
    };

    if amount <= 0.0 || state.session.lock.locked() {
        return Ok(empty);
    }

    // The frame of another monitor has no place for it.
    let shown = |bounds: &Rect| visible(*bounds) && bounds.clip(state.drawn_area()) == *bounds;
    let Some(bounds) = desktop.bounds().filter(shown) else {
        return Ok(empty);
    };

    let layers = overview.layers(state, &desktop, uploads, backdrops, bounds)?;
    let cache = overview.kept.is_some().then_some(&mut overview.previews);
    let result = build(state, &desktop, uploads, layers, cache)?;

    if state.capture.exclude.overview_redacted()
        && let Some(readback) = readback
    {
        let part = bounds.clip(readback).clip(state.drawn_area());

        if visible(part) {
            let redacted = desktop.with_exclusions(&state.capture.exclude);
            let image = paint_desktop(state, &redacted, uploads, backdrops, bounds)?;
            let frost = uploads.blur(&image, area(bounds), blur_spec(amount))?;
            let layers = DesktopLayers {
                bounds,
                image,
                frost,
            };
            let capture = build(state, &redacted, uploads, layers, None)?;
            let mut patch = uploads.layer(area(part))?;
            patch.overwrite(area(part), [0.0; 4])?;

            if let Some((_, blur)) = &capture.frost {
                patch.blurred(blur, area(part))?;
            } else if let Some((_, image)) = &capture.transition {
                patch.layer_image(image, area(part), 1.0)?;
            }

            patch.fill(area(part), [0.0, 0.0, 0.0, SCRIM * amount])?;

            if let Some((rect, image)) = &capture.cards {
                let cards_part = rect.clip(part);
                if visible(cards_part) {
                    patch.layer_image(image, area(cards_part), amount)?;
                }
            }

            let image = patch.finish();
            uploads.patch_capture(image)?;
        }
    }

    Ok(result)
}

impl Frame {
    pub fn paint(&self, state: &State, frame: &mut Paint<'_>, backdrops: &Backdrops) -> Result<()> {
        let coverage = self
            .frost
            .as_ref()
            .map(|(bounds, _)| *bounds)
            .or_else(|| self.transition.as_ref().map(|(bounds, _)| *bounds));
        if coverage != Some(state.drawn_area()) {
            scene::paint(state, frame, backdrops)?;
        }

        // Each part replaces what is there first, so parts that overlap do no harm.
        let damage = state.dirty.iter();
        for part in damage.map(|rect| rect.clip(coverage.unwrap_or_default())) {
            if !visible(part) {
                continue;
            }

            if let Some((_, blur)) = &self.frost {
                frame.blurred(blur, area(part))?;
            } else if let Some((_, image)) = &self.transition {
                frame.layer_image(image, area(part), 1.0)?;
            }

            frame.fill(area(part), [0.0, 0.0, 0.0, SCRIM * self.amount])?;

            if let Some((rect, image)) = &self.cards
                && visible(rect.clip(part))
            {
                frame.layer_image(image, area(rect.clip(part)), self.amount)?;
            }
        }

        Ok(())
    }
}
