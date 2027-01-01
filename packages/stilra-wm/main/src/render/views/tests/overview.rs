//! The workspace overview covers one monitor; the others go on as they are.
use super::*;
use crate::render::gpu::dumb::GpuDumbState;
use crate::render::overview::{
    OverviewState as _, OverviewTestsState as _, input::OverviewInputState as _,
};
use crate::window_management::overview::OverviewControlState as _;
use stilra_sys_vulkan::vk::sim_counters;

/// Large enough for the cards.
const FIRST: (i32, i32) = (640, 400);
const SECOND: (i32, i32) = (480, 360);

/// Lets the fades of the overview finish.
fn settle(state: &mut State) {
    state.advance_overview(stilra_sys::time::monotonic_ns() + 10_000_000_000);
}

/// Opens the overview on the first monitor.
fn open(state: &mut State) {
    for index in [1, 2] {
        let window = state.surfaces[index].id;
        state.model.insert_with_geometry(window, None, None);
    }

    state.cycle_overview();
    settle(state);
    assert!(state.render.anim.overview.amount() == 1.0);
}

#[stilra_unit::test]
fn the_overview_covers_its_monitor_and_no_other() {
    let (Some(mut whole), Some(mut split)) = (desktop_of(FIRST, SECOND), desktop_of(FIRST, SECOND))
    else {
        return eprintln!("skipped: no Vulkan device");
    };
    let ids: Vec<_> = split.state.outputs.iter().map(|output| output.id).collect();
    split.state.split_views(&ids);

    let mut check = |change: &dyn Fn(&mut State), what: &str| {
        change(&mut whole.state);
        change(&mut split.state);
        let expected = draw(&mut whole.state);
        let shown = draw(&mut split.state);

        for (monitor, (shown, expected)) in shown.iter().zip(&expected).enumerate() {
            assert!(shown == expected, "{what}: monitor {monitor}");
        }

        shown
    };

    let desktop = check(&|_| (), "the desktop");
    let opened = check(&open, "the overview");
    assert!(opened[0] != desktop[0], "it covers the first monitor");

    let closed = check(
        &|state| {
            state.finish_overview(false);
            settle(state);
        },
        "the desktop again",
    );
    assert!(closed[0] != opened[0]);
    assert!(closed[1] == opened[1], "the second one never showed it");
}

/// The frame of one monitor asked for one of the other, which asked for one of the first.
#[stilra_unit::test]
fn an_open_overview_draws_a_monitor_only_for_news() {
    let Some(mut split) = desktop_of(FIRST, SECOND) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let state = &mut split.state;
    let ids: Vec<_> = state.outputs.iter().map(|output| output.id).collect();
    state.split_views(&ids);
    open(state);

    // The first frame of the second monitor is news for its card, and then nothing is new.
    draw(state);
    draw(state);
    assert_eq!(waiting(state), []);

    // The feedback of a card is on the monitor of the overview only.
    state.damage_overview();
    assert_eq!(waiting(state), [ids[0]]);
    draw(state);
    assert_eq!(waiting(state), []);

    // What changes on the second monitor is on a card too.
    state.dirty.add(Rect::new(FIRST.0 + 8, 8, 4, 4));
    assert_eq!(waiting(state), [ids[1]]);
    draw(state);
    assert_eq!(waiting(state), [ids[0]]);
    draw(state);
    assert_eq!(waiting(state), []);
}

/// Draws what is damaged and then all of it anew: both must show the same. Returns the
/// image and the pixels each of the two frames shaded.
fn draw_twice(state: &mut State, what: &str) -> (Vec<u8>, [u64; 2]) {
    sim_counters::take();
    assert!(!state.dirty.is_empty(), "{what}: nothing to draw");
    state.gpu_compose_dumb(false).unwrap();
    let shaded = sim_counters::take().shaded_px;
    let shown = dump(state);

    state.dirty.add(state.bounds());
    state.gpu_compose_dumb(false).unwrap();
    assert!(shown == dump(state), "{what}: the frame is out of date");

    (shown, [shaded, sim_counters::take().shaded_px])
}

/// While only the overview changes, the desktop below it is not painted again.
#[stilra_unit::test]
fn frames_on_kept_layers_show_what_new_ones_do() {
    let Some(mut scene) = desktop_of(FIRST, SECOND) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let state = &mut scene.state;
    let step = |state: &mut State| {
        let now = state.render.anim.overview.now();
        state.advance_overview(now + 30_000_000);
    };
    state.render.anim.configure(Default::default());
    draw(state);

    for index in [1, 2] {
        let window = state.surfaces[index].id;
        state.model.insert_with_geometry(window, None, None);
    }

    state.cycle_overview();
    draw_twice(state, "the first frame");
    let mut images = Vec::new();

    while state.render.anim.overview.animating() {
        step(state);
        images.push(draw_twice(state, "opening").0);
    }
    assert!(images.len() > 3 && images.windows(2).all(|pair| pair[0] != pair[1]));

    // The pointer goes to a card: the feedback fades in on what is there.
    assert!(
        state
            .render
            .gpu
            .as_ref()
            .unwrap()
            .core
            .canvas
            .keeps_layer(2)
    );
    state.hover_first_card(true);
    let (calm, _) = draw_twice(state, "before the feedback");

    while state.render.anim.overview.animating() {
        step(state);
        let (shown, [kept, anew]) = draw_twice(state, "feedback");
        // The cards cover most of this small monitor.
        assert!(kept * 3 < anew * 2, "{kept} of {anew} pixels for a card");
        images.push(shown);
    }
    assert!(images.last() != Some(&calm), "the card changed");

    // A window below the blur moves together with the feedback, before it or after it.
    for (window_first, y) in [(true, 300), (false, 330)] {
        let old = state.surfaces[2].rect.unwrap();
        let new = Rect::new(4, y, 40, 20);
        let move_window = |state: &mut State| {
            state.surfaces[2].rect = Some(new);
            state.dirty.add(old);
            state.dirty.add(new);
        };

        if window_first {
            move_window(state);
        }
        state.hover_first_card(!window_first);
        step(state);
        if !window_first {
            move_window(state);
        }

        let before = images.pop().unwrap();
        let (shown, _) = draw_twice(state, "news below the blur");
        let start = ((y + 10) * state.w) as usize * 4;
        let below = start..start + 40 * 4;
        assert!(
            shown[below.clone()] != before[below],
            "the blur follows the window"
        );
        images.push(shown);
    }

    // An idle renderer frees the layers.
    let canvas = &mut state.render.gpu.as_mut().unwrap().core.canvas;
    assert!(canvas.keeps_layer(0));
    canvas.trim_idle_uploads(0).unwrap();
    assert!(!canvas.keeps_layer(0));
    state.hover_first_card(false);
    step(state);
    draw_twice(state, "after a rest");

    state.finish_overview(true);
    draw_twice(state, "before it closes");

    while state.render.anim.overview.animating() {
        step(state);
        draw_twice(state, "closing");
    }
}

#[stilra_unit::test]
fn cards_lost_during_a_draw_route_the_pointer_after_it() {
    let Some(mut desktop) = desktop_of(FIRST, SECOND) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let state = &mut desktop.state;
    open(state);

    // The last windows go away while the overview is open.
    for index in [1, 2] {
        let window = state.surfaces[index].id;
        state.model.remove(window);
    }

    let under = state.surfaces[1].rect.expect("a placed surface");
    state.pointer.hover.position = (f64::from(under.x + 1), f64::from(under.y + 1));
    assert!(state.pointer.hover.over.is_none());

    draw(state);
    assert!(
        state.render.anim.overview.session.is_none(),
        "no cards left"
    );
    assert!(state.pointer.hover.over.is_none(), "not routed mid-draw");

    state.settle_overview_pointer();
    assert!(state.pointer.hover.over.is_some(), "routed after the draw");
}
