//! What is drawn over the windows, on several monitors: every frame draws its part only.
use super::*;

/// Large enough for a notice.
const FIRST: (i32, i32) = (640, 400);
const SECOND: (i32, i32) = (480, 360);

#[stilra_unit::test]
fn overlays_are_drawn_on_the_monitors_that_show_them() {
    let (Some(mut whole), Some(mut split)) = (desktop_of(FIRST, SECOND), desktop_of(FIRST, SECOND))
    else {
        return eprintln!("skipped: no Vulkan device");
    };
    let ids: Vec<_> = split.state.outputs.iter().map(|output| output.id).collect();
    split.state.split_views(&ids);
    let mut last = Vec::new();

    let mut check = |pointer: bool, change: &dyn Fn(&mut State), changed: [bool; 2], what: &str| {
        change(&mut whole.state);
        change(&mut split.state);
        let expected = draw_with(&mut whole.state, pointer);
        let shown = draw_with(&mut split.state, pointer);

        for monitor in [0, 1] {
            assert!(
                shown[monitor] == expected[monitor],
                "{what}: monitor {monitor}"
            );
            assert_eq!(
                last.get(monitor) != Some(&shown[monitor]),
                changed[monitor],
                "{what}: monitor {monitor}"
            );
        }

        assert_eq!(
            waiting(&mut split.state),
            [],
            "{what}: nothing is left to draw"
        );
        last = shown;
    };

    check(false, &|_| (), [true, true], "the desktop");

    let theme = stilra_config::Theme::default();
    let ring = |area: Rect| {
        let theme = &theme;
        move |state: &mut State| {
            let bounds = state.bounds();
            state.capture.indicator.configure(theme, None);
            state.capture.indicator.mark(area, bounds, &mut state.dirty);
        }
    };
    let (left, right) = (
        Rect::new(20, 80, 90, 60),
        Rect::new(FIRST.0 + 20, 80, 90, 60),
    );
    let across = Rect::new(FIRST.0 - 50, 80, 100, 60);
    check(false, &ring(left), [true, false], "a share on the first");
    check(false, &ring(right), [true, true], "a share on the second");
    check(false, &ring(across), [true, true], "a share across both");
    check(
        false,
        &|state| state.dirty.add(Rect::new(FIRST.0 + 200, 10, 4, 4)),
        [false, false],
        "a frame beside a share",
    );

    // The backend asks for the frame when the pointer moves.
    let pointer = |x: i32| {
        move |state: &mut State| {
            state.pointer.hover.position = (x.into(), 200.);
            state.dirty.add(state.bounds());
        }
    };
    check(true, &pointer(100), [true, false], "the pointer");
    check(
        true,
        &pointer(FIRST.0 - 2),
        [true, true],
        "the pointer at the border",
    );
    check(
        true,
        &pointer(FIRST.0 + 100),
        [true, true],
        "the pointer on the second",
    );

    let second = ids[1];
    let blank = |state: &mut State| {
        state.session.idle.outputs_off.push(second);
        state.dirty.add(state.outputs[1].canvas);
    };
    check(true, &blank, [false, true], "the second is dark");
}
