//! The workspace overview covers one monitor; the others go on as they are.
use super::*;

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

/// Ids of the monitors that still have something to draw.
fn waiting(state: &mut State) -> Vec<u32> {
    state.deal_damage();
    let outputs = state.views.outputs().into_iter();

    outputs
        .filter(|id| state.in_view(*id, |state| !state.dirty.is_empty()))
        .collect()
}

#[stilra_unit::test]
fn the_overview_covers_its_monitor_and_no_other() {
    let (Some(mut whole), Some(mut split)) =
        (desktop_of(FIRST, SECOND), desktop_of(FIRST, SECOND))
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
