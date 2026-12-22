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
use stilra_sys_vulkan::vk::{BlurSpec, Blurred, LayerImage, Paint, Uploads};
use wm_core::layout::Rect;

pub(super) const CHROME_TEXTURE: u32 = u32::MAX - 4;

#[derive(Default)]
pub(super) struct Chrome(u64);

impl Chrome {
    pub fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
        if !state.render.anim.overview.visible() || state.session.lock.locked() {
            return Ok(());
        }

        if let Some((rect, pixels, generation)) = state.render.anim.overview.pixels() {
            let fresh = uploads.texture(CHROME_TEXTURE, rect.w as u32, rect.h as u32, true)?;

            if fresh || self.0 != generation {
                uploads.write(
                    CHROME_TEXTURE,
                    area(Rect::new(0, 0, rect.w, rect.h)),
                    pixels,
                    &[],
                )?;
                self.0 = generation;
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

    let result = build(state, &desktop, uploads, backdrops, bounds, amount)?;

    if state.capture.exclude.overview_redacted()
        && let Some(readback) = readback
    {
        let part = bounds.clip(readback).clip(state.drawn_area());

        if visible(part) {
            let redacted = desktop.with_exclusions(&state.capture.exclude);
            let capture = build(state, &redacted, uploads, backdrops, bounds, amount)?;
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

fn build(
    state: &State,
    desktop: &Scene<'_>,
    uploads: &mut Uploads<'_>,
    backdrops: &Backdrops,
    bounds: Rect,
    amount: f32,
) -> Result<Frame> {
    let mut result = Frame {
        frost: None,
        transition: None,
        cards: None,
        amount,
    };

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
    let grid = Grid::overview(amount);
    let spec = BlurSpec {
        scale: grid.scale,
        sigma: grid.sigma(),
        reach: grid.reach(),
        frost: 0,
        smooth: false,
    };

    let frost = uploads.blur(&image, area(bounds), spec)?;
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

        if let Some((bounds, blur)) = &self.frost {
            frame.blurred(blur, area(*bounds))?;
        } else if let Some((bounds, image)) = &self.transition {
            frame.layer_image(image, area(*bounds), 1.0)?;
        }

        if let Some(bounds) = coverage {
            frame.fill(area(bounds), [0.0, 0.0, 0.0, SCRIM * self.amount])?;
        }

        if let Some((rect, image)) = &self.cards {
            frame.layer_image(image, area(*rect), self.amount)?;
        }

        Ok(())
    }
}
