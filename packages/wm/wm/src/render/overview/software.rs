use super::{Rect, SCRIM, Scene, blur_mix};
use crate::{
    render::{
        animated,
        effects::{FrameBlur, Grid},
        fill,
    },
    state::State,
};

use std::convert::Infallible;
use stilra_sys::opacity::{Backdrop, blend};

#[derive(Default)]
pub(super) struct Scratch {
    blur: FrameBlur,
    pictures: animated::Scratch,
    preview: Vec<u8>,
    outgoing: Vec<u8>,
}

pub(crate) fn paint(state: &mut State) {
    if !state.anim.overview.visible() || state.session_lock.locked() {
        return;
    }

    let mut scratch = std::mem::take(&mut state.anim.overview.software);
    let mut frame = std::mem::take(&mut state.frame);
    let desktop = crate::effects::Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: state.bounds(),
        background: state.desktop_pixel(),
        pixel_pool: state.pixel_pool.as_ref(),
    };

    let scene = Scene::from_state(state, desktop);
    scratch.paint(&scene, &mut frame, state.w as usize);
    state.frame = frame;
    state.anim.overview.software = scratch;
}

impl Scratch {
    fn paint(&mut self, scene: &Scene<'_>, frame: &mut [u8], stride: usize) {
        let Some(bounds) = scene.bounds() else { return };
        let amount = scene.overview.amount();

        if amount <= 0.0 || bounds.is_empty() {
            return;
        }

        if let Some((workspace, weight)) = scene.outgoing() {
            self.pictures(scene, workspace, bounds, true);
            composite(
                frame,
                stride,
                bounds,
                &self.outgoing,
                (weight * 100.0).round() as u8,
                false,
            );
        }

        self.blur.apply(
            frame,
            stride,
            bounds,
            &Grid::overview(amount),
            (SCRIM * amount, blur_mix(amount)),
        );
        let opacity = (amount * 100.0).round() as u8;

        if let Some((area, pixels, _)) = scene.overview.pixels() {
            composite(frame, stride, area, pixels, opacity, true);
        }

        for (workspace, area) in scene.previews() {
            self.pictures(scene, workspace, area, false);
            composite(frame, stride, area, &self.preview, opacity, false);
        }
    }

    fn pictures(&mut self, scene: &Scene<'_>, workspace: usize, area: Rect, outgoing: bool) {
        let pixels = if outgoing {
            &mut self.outgoing
        } else {
            &mut self.preview
        };
        let local = Rect::new(0, 0, area.w, area.h);
        let width = local.w as usize;
        pixels.resize(width * local.h as usize * 4, 0);
        fill::fill(pixels, width, local, scene.desktop.background);

        let result: Result<(), Infallible> = scene.draw(workspace, local, |_, picture, visual| {
            animated::paint(
                pixels,
                width,
                &picture,
                visual,
                visual.visible(),
                &mut self.pictures,
            );
            Ok(())
        });
        let Ok(()) = result;
    }
}

fn composite(frame: &mut [u8], stride: usize, area: Rect, pixels: &[u8], opacity: u8, alpha: bool) {
    let start = (area.y as usize * stride + area.x as usize) * 4;
    let width = area.w as usize;
    let dest = frame[start..].as_chunks_mut::<4>().0.chunks_mut(stride);

    for (row, source) in dest.zip(pixels.as_chunks::<4>().0.chunks_exact(width)) {
        blend(&mut row[..width], source, Backdrop::Frame, opacity, alpha);
    }
}
