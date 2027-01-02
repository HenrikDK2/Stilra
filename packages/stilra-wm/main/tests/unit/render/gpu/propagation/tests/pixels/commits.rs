//! A client changes while the visible placement and all decorations stay fixed.
use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;
use wm_render::commit_damage::DamageStateOps as _;
use wm_view_model::animation_path::Visual;

fn reference(state: &mut State, graphics: &Rc<QuadPipelines>, patch: Option<Rect>) -> Vec<u8> {
    state.dirty.clear();
    state.dirty.add(state.bounds());
    render_frame(
        state,
        &mut Canvas::new(graphics.clone(), 96, 96).unwrap(),
        &mut BlurCaches::default(),
        state.surfaces[0].id,
        patch,
        true,
    )
}

fn compare(state: &mut State, graphics: &Rc<QuadPipelines>, patch: Rect, case: &str) {
    let source = state.surfaces[0].id;
    let mut canvas = Canvas::new(graphics.clone(), 96, 96).unwrap();
    let mut caches = BlurCaches::default();
    let mut propagation = Propagation::default();
    let initial = reference(state, graphics, None);
    propagation.apply(state, &mut caches);
    assert!(initial == render(state, &mut canvas, &mut caches, source, None));

    state.dirty.clear();
    state.surfaces[0].damage.add(patch);
    state.damage_committed_surface(0);
    propagation.commit(&state.surfaces[0]);
    state.surfaces[0].damage.clear();
    propagation.apply(state, &mut caches);
    let actual = render(state, &mut canvas, &mut caches, source, Some(patch));
    let expected = reference(state, graphics, Some(patch));
    assert!(initial != expected, "the patch must affect visible pixels");
    super::evidence::assert_pixels(case, 96, 96, &expected, &actual);
}

pub(super) fn check(graphics: &Rc<QuadPipelines>) {
    for (incoming, blur, side, case) in [
        (false, false, 96, "shift"),
        (true, false, 96, "incoming"),
        (false, true, 96, "blurred-shift"),
        (false, true, 64, "scaled-shift"),
    ] {
        with_scene(usize::from(blur), |state| {
            resize(state, 96);
            let base = state.bounds();
            let lower = &mut state.surfaces[0];
            lower.order.layer = 0;
            lower.rect = (!incoming).then_some(base);
            lower.visual = Some(Visual {
                base,
                tile: Rect::new(48, 0, side, side),
                opacity: 100,
                clip: Some(base),
                stretch: side != 96,
            });
            if blur {
                state.surfaces[1].material.effects.blur = 3;
            }
            compare(state, graphics, Rect::new(8, 24, 12, 12), case);
        });
    }
    for blur in [false, true] {
        with_scene(if blur { 2 } else { 1 }, |state| {
            resize(state, 96);
            state.render.effects_enabled = blur;
            let barrier = &mut state.surfaces[1];
            barrier.material.effects.blur = 0;
            barrier.decoration.border = true;
            barrier.decoration.indicator.handle = false;
            barrier.decoration.outline.inactive = [90, 50, 20, 64];
            barrier.decoration.border_color = [90, 50, 20, if blur { 255 } else { 64 }];
            barrier.image.alpha = false;
            barrier.image.solid_pixel = Some([70, 50, 30, 255]);
            let content = barrier.content();
            barrier.image.w = content.w;
            barrier.image.h = content.h;
            let patch = Rect::new(0, 24, barrier.border_width(), 16);
            if blur {
                state.surfaces[2].material.effects.blur = 3;
            }
            let case = if blur {
                "inactive-outline"
            } else {
                "translucent-outline"
            };
            compare(state, graphics, patch, case);
        });
    }
}
