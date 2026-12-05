use super::{Scene, State, image_rect, pixels, visibility};

pub(in crate::render) fn covers_output(state: &State) -> bool {
    state.surfaces.iter().any(|w| {
        w.rect.is_some()
            && w.hdr
                .as_ref()
                .is_some_and(|h| matches!(h.path.get(), Some("copy" | "direct")))
            && image_rect(w).clip(state.bounds()) == state.bounds()
    })
}

pub(crate) fn paint(state: &mut State) {
    if !state.hdr_active {
        return;
    }

    let scene = Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: state.bounds(),
        background: state.desktop_pixel(),
        pixel_pool: state.pixel_pool.as_ref(),
    };

    for surface in scene.ordered() {
        let Some(h) = &surface.hdr else { continue };

        if surface.rect.is_none() || !matches!(h.path.get(), Some("direct" | "copy" | "over")) {
            continue;
        }

        let area = image_rect(surface);
        let copy = h.path.get() == Some("copy");
        let out = state.output_color.as_mut().unwrap();
        let mut cache = h.output.borrow_mut();
        let t = (!copy).then(|| {
            pixels::Output::get(
                &mut cache,
                h.source,
                out.description,
                surface.ten_bit,
                out.options(),
            )
        });

        for r in state
            .dirty
            .iter()
            .enumerate()
            .flat_map(|(i, r)| visibility::pieces(r.clip(area), &[], state.dirty.previous(i)))
            .filter(|r| r.w > 0 && r.h > 0)
        {
            pixels::paint_rect(surface, h, r, out, t, scene, &state.frame);
        }
    }
}
