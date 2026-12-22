use super::{
    effects::{self, Backdrops},
    scene::{self, area, visible},
};

use crate::{
    render::{
        animated::Placement,
        effects::Grid,
        overview::{SCRIM, Scene, blur_mix},
    },
    state::State,
};

use std::io::Result;
use stilra_sys_vulkan::vk::{BlurSpec, Blurred, Canvas, LayerImage, Paint, Uploads};
use wm_core::layout::Rect;

pub(super) const CHROME_TEXTURE: u32 = u32::MAX - 4;

/// Ids of the layers kept from frame to frame.
const DESKTOP: u32 = 0;
const FROST: u32 = 1;

/// What the overview keeps between frames: while only the feedback of its cards changes, or
/// how far it is open, the desktop below is the picture of the frame before.
#[derive(Default)]
pub(super) struct Overview {
    /// Generation of the uploaded chrome.
    chrome: u64,
    kept: Option<Kept>,
}

/// The kept layers, which the canvas may have freed since.
#[derive(Clone, Copy)]
struct Kept {
    bounds: Rect,
    /// How far open the blur was made for.
    amount: f32,
}

impl Overview {
    /// Before the damage of a frame is final: decides whether it draws on kept layers, and
    /// widens the damage when it does not.
    pub fn plan(&mut self, state: &mut State, canvas: &Canvas) {
        let overview = &state.render.anim.overview;
        let usable = state.draws_overview()
            && !state.dirty.changes_scene()
            && !state.capture.reads_frame()
            && overview.outgoing().is_none()
            && canvas.keeps_layer(DESKTOP);

        let area = state.overview_area();
        let here = area.clip(state.drawn_area()) == area;
        self.kept = self
            .kept
            .filter(|kept| usable && here && kept.bounds == area);
        state.place_overview(self.kept.is_some());
    }

    /// Frees the layers this frame does not use for whatever else it draws.
    pub fn release(&self, uploads: &mut Uploads<'_>) {
        uploads.release_kept(|_| self.kept.is_some());
    }

    /// The frame that wrote the layers was not submitted.
    pub fn forget(&mut self) {
        self.kept = None;
    }

    pub fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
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
}

pub(super) struct Frame {
    frost: Option<(Rect, Blurred)>,
    transition: Option<(Rect, LayerImage)>,
    cards: Option<(Rect, LayerImage)>,
    amount: f32,
}

pub(super) fn prepare(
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
    let result = build(state, &desktop, uploads, bounds, layers)?;

    if state.capture.exclude.overview_redacted()
        && let Some(readback) = readback
    {
        let part = bounds.clip(readback).clip(state.drawn_area());

        if visible(part) {
            let redacted = desktop.with_exclusions(&state.capture.exclude);
            let image = paint_desktop(state, &redacted, uploads, backdrops, bounds)?;
            let frost = uploads.blur(&image, area(bounds), blur_spec(amount))?;
            let capture = build(state, &redacted, uploads, bounds, (image, frost))?;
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

impl Overview {
    /// The desktop and its blur, kept for the next frame unless a workspace fades out.
    fn layers(
        &mut self,
        state: &State,
        desktop: &Scene<'_>,
        uploads: &mut Uploads<'_>,
        backdrops: &Backdrops,
        bounds: Rect,
    ) -> Result<(LayerImage, Blurred)> {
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
            self.kept = Some(Kept { bounds, amount });
        }

        Ok((image, frost))
    }
}

fn blur_spec(amount: f32) -> BlurSpec {
    let grid = Grid::overview(amount);

    BlurSpec {
        scale: grid.scale,
        sigma: grid.sigma(),
        reach: grid.reach(),
        frost: 0,
        smooth: false,
    }
}

/// Paints all of the desktop, with the workspace that fades out over it.
fn paint_desktop(
    state: &State,
    desktop: &Scene<'_>,
    uploads: &mut Uploads<'_>,
    backdrops: &Backdrops,
    bounds: Rect,
) -> Result<LayerImage> {
    let outgoing = if let Some((workspace, weight)) = desktop.outgoing() {
        let mut layer = uploads.layer(area(bounds))?;
        paint_workspace(desktop, &mut layer, workspace, bounds)?;
        Some((layer.finish(), weight))
    } else {
        None
    };

    let mut layer = uploads.layer(area(bounds))?;
    // The blur samples the whole layer, so draw all of it, not only the damage.
    if let Some(exclude) = desktop.exclude {
        scene::paint_whole_excluding(state, &mut layer, backdrops, bounds, exclude)?;
    } else {
        scene::paint_whole(state, &mut layer, backdrops, bounds)?;
    }

    if let Some((image, weight)) = &outgoing {
        layer.layer_image(image, area(bounds), *weight)?;
    }

    let image = layer.finish();

    if let Some((outgoing, _)) = outgoing {
        uploads.recycle_layer(outgoing);
    }

    Ok(image)
}

fn build(
    state: &State,
    desktop: &Scene<'_>,
    uploads: &mut Uploads<'_>,
    bounds: Rect,
    (image, frost): (LayerImage, Blurred),
) -> Result<Frame> {
    let amount = state.render.anim.overview.amount();
    let mut result = Frame {
        frost: None,
        transition: None,
        cards: None,
        amount,
    };
    let mix = blur_mix(amount);

    if mix < 1.0 {
        let mut layer = uploads.layer(area(bounds))?;
        layer.blurred(&frost, area(bounds))?;
        let blurred = layer.finish();
        let mut layer = uploads.layer(area(bounds))?;
        layer.overwrite(area(bounds), [0.0; 4])?;
        layer.layer_image(&image, area(bounds), 1.0)?;
        layer.layer_image(&blurred, area(bounds), mix)?;
        result.transition = Some((bounds, layer.finish()));
        uploads.recycle_layer(blurred);
    } else {
        result.frost = Some((bounds, frost));
    }

    if let Some((rect, _, _)) = state.render.anim.overview.pixels() {
        let mut layer = uploads.layer(area(rect))?;
        layer.overwrite(area(rect), [0.0; 4])?;
        layer.blit(CHROME_TEXTURE, area(rect), area(rect), 1.0)?;

        for (workspace, clip) in desktop.previews() {
            paint_workspace(desktop, &mut layer, workspace, clip)?;
        }

        result.cards = Some((rect, layer.finish()));
    }

    Ok(result)
}

fn paint_workspace(
    desktop: &Scene<'_>,
    frame: &mut Paint<'_>,
    workspace: usize,
    bounds: Rect,
) -> Result<()> {
    frame.overwrite(area(bounds), scene::background(desktop.desktop.background))?;
    desktop.draw(workspace, bounds, |surface, picture, visual| {
        let place = Placement::animated(&picture, visual);
        let clip = visual.visible();
        let opacity = place.opacity * (picture.multiplier as f32 / u32::MAX as f32);
        scene::border(frame, place.outline, clip, place.border)?;

        if desktop.effects && surface.material.force_opaque {
            let content = place.content.clip(clip);

            if visible(content) {
                frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
            }
        }

        if let Some(color) = picture.solid {
            scene::solid(frame, &place, clip, color, opacity)
        } else if surface.image.w > 0 && surface.image.h > 0 {
            scene::blit(frame, surface.id, &place, clip, opacity)
        } else {
            Ok(())
        }
    })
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
