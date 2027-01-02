//! Opaque synchronized subsurfaces cover their parent, on the whole compositor.

use wm::testing::pass::subsurface::pair;
use wm_commit_apply::subsurfaces::SubsurfacesStateOps;
use wm_commit_apply::timing::TimingStateOps;
use wm_core::layout::Rect;
use wm_focus::place::PlaceState as _;
use wm_gpu_scene::effects::Backdrops;
use wm_gpu_scene::occlusion::{Visible, cover};
use wm_gpu_scene::scene;
use wm_lifecycle::hooks::WindowManager;
use wm_output::scale::Scale;
use wm_state::State;
use wm_state::picture::{Placement, Visual};

const DAMAGE: Rect = Rect {
    x: 0,
    y: 0,
    w: 95,
    h: 48,
};

fn setup(state: &mut State) {
    for s in &mut state.surfaces {
        s.mapped = true;
        s.rect = Some(DAMAGE);
        s.image.w = DAMAGE.w;
        s.image.h = DAMAGE.h;
    }
    let top = &mut state.surfaces[1];
    top.image.alpha = true;
    top.scaling.current.destination = Some((DAMAGE.w, DAMAGE.h));
    top.regions.opaque.add(DAMAGE);
}

fn covered(state: &State) -> Option<Rect> {
    let surface = &state.surfaces[1];
    cover(
        state,
        surface,
        &Placement::of(surface)?,
        DAMAGE,
        &Backdrops::new(),
    )
}

#[stilra_unit::test]
fn only_static_identity_children_at_full_opacity_cover() {
    let (_display, mut state, _connection) = pair();
    setup(&mut state);
    state.render.effects_enabled = true;
    assert_eq!(covered(&state), Some(DAMAGE));
    state.surfaces[1].rect = Some(Rect::new(-8, 4, DAMAGE.w, DAMAGE.h));
    assert_eq!(covered(&state), Some(Rect::new(0, 4, 87, 44)));
    state.surfaces[1].rect = Some(DAMAGE);
    state.surfaces[1].visual = Some(Visual {
        base: DAMAGE,
        tile: DAMAGE,
        opacity: 100,
        clip: None,
        stretch: false,
    });
    assert_eq!(covered(&state), None);
    state.surfaces[1].visual = None;
    state.surfaces[1].scale = Scale::from_120(138);
    assert_eq!(covered(&state), None);
    state.surfaces[1].scale = Scale::ONE;
    state.surfaces[1].scaling.current.destination = Some((DAMAGE.w * 2, DAMAGE.h));
    assert_eq!(covered(&state), None);
    state.surfaces[1].scaling.current = Default::default();
    state.surfaces[1].scaling.current.source = Some([4., 1., 40., 20.]);
    assert_eq!(covered(&state), None);
    state.surfaces[1].scaling.current = Default::default();
    state.surfaces[1].scaling.current.transform.0 = 2;
    assert_eq!(covered(&state), None);
    state.surfaces[1].scaling.current = Default::default();
    state.surfaces[1].material.effects.blur = 9;
    assert_eq!(covered(&state), None);
    state.surfaces[1].material.effects.blur = 0;
    state.surfaces[1].material.effects.opacity = 85;
    assert_eq!(covered(&state), None);
    state.surfaces[1].material.effects.opacity = 100;
    assert_eq!(covered(&state), Some(DAMAGE));
    state.surfaces[1]
        .regions
        .opaque
        .subtract(Rect::new(0, 0, 1, 1));
    assert_eq!(covered(&state), None);
    state.surfaces[1].regions.opaque.add(DAMAGE);
    state.surfaces[1].hints.alpha_modifier.apply(u32::MAX - 1);
    assert_eq!(covered(&state), None);
}

#[stilra_unit::test]
fn fractional_coverage_requires_the_entire_logical_viewport() {
    let (_display, mut state, _connection) = pair();
    setup(&mut state);
    let tile = Rect::new(1342, 0, 2518, 1440);
    let scale = Scale::from_120(138);
    let logical = Rect::new(0, 0, 2190, 1252);
    let parent = &mut state.surfaces[0];
    parent.scale = scale;
    parent.rect = Some(tile);
    (parent.image.w, parent.image.h) = (2519, 1440);
    let child = &mut state.surfaces[1];
    child.scale = scale;
    child.scaling.current.destination = Some((logical.w, logical.h));
    (child.image.w, child.image.h) = (2519, 1440);
    child.regions.opaque.add(logical);
    state.position_children();

    // The logical viewport rounds one pixel wider than the parent's tile.
    let edge = Rect::new(3859, 0, 3, 1440);
    let visible = |state: &State, damage| {
        let surface = &state.surfaces[1];
        cover(
            state,
            surface,
            &Placement::of(surface)?,
            damage,
            &Backdrops::new(),
        )
    };
    assert_eq!(visible(&state, tile), Some(tile));
    assert_eq!(visible(&state, edge), Some(Rect::new(3859, 0, 2, 1440)));
    let mut visibility = Visible::default();
    let stack = [
        (
            0,
            &state.surfaces[0],
            Placement::of(&state.surfaces[0]).unwrap(),
        ),
        (
            0,
            &state.surfaces[1],
            Placement::of(&state.surfaces[1]).unwrap(),
        ),
    ];
    visibility.compute(&state, &stack, edge, &Backdrops::new());
    assert_eq!(visibility.open, [Rect::new(3861, 0, 1, 1440)]);
    assert!(visibility.of(0).is_empty());
    assert_eq!(visibility.of(1), [Rect::new(3859, 0, 2, 1440)]);

    state.surfaces[1]
        .regions
        .opaque
        .subtract(Rect::new(2189, 1251, 1, 1));
    assert_eq!(visible(&state, tile), None);
    assert_eq!(visible(&state, edge), None);
}

#[stilra_unit::test]
fn opaque_child_follows_parent_commit() {
    let (_display, mut state, _connection) = pair();
    setup(&mut state);
    let child = state.surfaces[1].obj.clone();
    let parent = state.surfaces[0].obj.clone();
    state.surfaces[1].regions.pending_opaque = Some(Default::default());
    state.surfaces[1].staged.dirty = true;
    SubsurfacesStateOps::commit::<WindowManager>(&mut state, &child);
    assert_eq!(covered(&state), Some(DAMAGE));
    SubsurfacesStateOps::commit::<WindowManager>(&mut state, &parent);
    TimingStateOps::schedule_commits::<WindowManager>(&mut state).unwrap();
    assert!(!state.surfaces[1].regions.opaque.covers(DAMAGE));
    assert_eq!(covered(&state), None);
}

#[stilra_unit::test]
fn detaching_a_child_reveals_its_parent_across_both_damage_clips() {
    let (_display, mut state, _connection) = pair();
    setup(&mut state);
    let clips = [Rect::new(0, 0, 40, 48), Rect::new(40, 0, 55, 48)];
    let mut visibility = Visible::default();
    let mut parent_visible = |state: &State, shown: bool| {
        let stack: Vec<_> = state
            .surfaces
            .iter()
            .filter_map(|s| Some((0, s, Placement::of(s)?)))
            .collect();
        for clip in clips {
            visibility.compute(state, &stack, clip, &Backdrops::new());
            if shown {
                assert_eq!(visibility.of(0), [clip]);
            } else {
                assert!(visibility.of(0).is_empty());
                assert_eq!(visibility.of(1), [clip]);
            }
        }
    };
    parent_visible(&state, false);
    state.dirty.clear();
    state.surfaces[1].staged.buffer = wm_buffer::staged::Update::Clear;
    state.surfaces[1].staged.dirty = true;
    let child = state.surfaces[1].obj.clone();
    let parent = state.surfaces[0].obj.clone();
    SubsurfacesStateOps::commit::<WindowManager>(&mut state, &child);
    parent_visible(&state, false);
    SubsurfacesStateOps::commit::<WindowManager>(&mut state, &parent);
    TimingStateOps::schedule_commits::<WindowManager>(&mut state).unwrap();
    assert!(!state.surfaces[1].mapped);
    assert!(state.dirty.iter().any(|rect| rect.clip(DAMAGE) == DAMAGE));
    // The test parent has no shell role to assign a tile on rearrange.
    state.surfaces[0].rect = Some(DAMAGE);
    parent_visible(&state, true);
}

#[stilra_unit::test]
fn clipping_the_parent_preserves_vulkan_pixels() {
    use std::rc::Rc;
    use stilra_sys_vulkan::vk::{Canvas, Device, QuadPipelines};

    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let (_display, mut state, _connection) = pair();
    setup(&mut state);
    let logical = Rect::new(0, 0, 83, 42);
    state.surfaces[1].scale = Scale::from_120(138);
    state.surfaces[1].scaling.current.destination = Some((logical.w, logical.h));
    state.surfaces[1].regions.opaque = Default::default();
    let render = |state: &State| {
        let mut canvas = Canvas::new(graphics.clone(), DAMAGE.w as u32, DAMAGE.h as u32).unwrap();
        let mut uploads = canvas.uploads().unwrap();
        for (index, surface) in state.surfaces.iter().enumerate() {
            uploads
                .linear_texture(
                    surface.id,
                    DAMAGE.w as u32,
                    DAMAGE.h as u32,
                    surface.image.alpha,
                )
                .unwrap();
            let pixels = (0..DAMAGE.w * DAMAGE.h)
                .flat_map(|i| {
                    [
                        (i % 165) as u8,
                        (i / 9 % 165) as u8,
                        (index * 153) as u8,
                        255,
                    ]
                })
                .collect::<Vec<_>>();
            uploads
                .write(surface.id, scene::area(DAMAGE), &pixels, &[])
                .unwrap();
        }

        let mut frame = uploads.paint().unwrap();
        scene::paint_whole(state, &mut frame, &Backdrops::new(), DAMAGE).unwrap();
        drop(frame.submit().unwrap());
        canvas.completed().unwrap();
        canvas.dump().unwrap()
    };
    for tile in [DAMAGE, Rect::new(-8, 4, DAMAGE.w, DAMAGE.h)] {
        state.surfaces[1].regions.opaque.add(logical);
        state.surfaces[1].rect = Some(tile);
        let mut visibility = Visible::default();
        let stack = [
            (
                0,
                &state.surfaces[0],
                Placement::of(&state.surfaces[0]).unwrap(),
            ),
            (
                0,
                &state.surfaces[1],
                Placement::of(&state.surfaces[1]).unwrap(),
            ),
        ];
        visibility.compute(&state, &stack, DAMAGE, &Backdrops::new());
        assert_eq!(visibility.of(1), [tile.clip(DAMAGE)]);
        assert!(
            visibility
                .of(0)
                .iter()
                .all(|rect| rect.clip(tile).is_empty())
        );
        let pixels = render(&state);
        state.surfaces[1].regions.opaque = Default::default();
        assert_eq!(covered(&state), None);
        assert_eq!(pixels, render(&state));
    }
}
