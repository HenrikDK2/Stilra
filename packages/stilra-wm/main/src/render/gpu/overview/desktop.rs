//! Painting the desktop the overview shows behind its cards.

use super::*;

pub(super) fn blur_spec(amount: f32) -> BlurSpec {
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
pub(super) fn paint_desktop(
    state: &State,
    desktop: &Scene<'_>,
    uploads: &mut Uploads<'_>,
    backdrops: &Backdrops,
    bounds: Rect,
) -> Result<LayerImage> {
    let outgoing = if let Some((workspace, weight)) = desktop.outgoing() {
        let mut layer = uploads.layer(area(bounds))?;
        paint_workspace(state, desktop, &mut layer, workspace, bounds)?;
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

pub(super) fn build(
    state: &State,
    desktop: &Scene<'_>,
    uploads: &mut Uploads<'_>,
    layers: DesktopLayers,
    preview_cache: Option<&mut Option<PreviewLayout>>,
) -> Result<Frame> {
    let DesktopLayers {
        bounds,
        image,
        frost,
    } = layers;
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
        result.cards = Some((
            rect,
            cards::draw(state, desktop, uploads, rect, preview_cache)?,
        ));
    }

    Ok(result)
}
