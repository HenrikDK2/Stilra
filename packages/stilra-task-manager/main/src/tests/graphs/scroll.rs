use super::*;
use crate::motion::Motion;
use stilra_app::wl::{monotonic_ns, seat::ScrollSource};

#[test]
fn scrolling_retests_the_stationary_pointer_without_replacing_keyboard_inspection() {
    for keyboard in [false, true] {
        let mut app = fixture();
        history(&mut app);
        app.motion = Motion::new(120_000_000);
        app.switch(Hit::Performance);
        let hero = app.charts().hero;
        let point = (hero.center().0, hero.bottom() - 3);
        app.pointer = Some(point);
        app.graph_wheel(PointerEvent::Scroll {
            vertical: 10.,
            horizontal: 0.,
            source: ScrollSource::Wheel,
            notches: (0., 1.),
            stop: (false, false),
            mods: Default::default(),
            time: 1,
        });
        assert!(app.performance.inspected.is_some());
        if keyboard {
            press(&mut app, key::LEFT, key::NONE);
        }
        let selected = app.performance.inspected;
        assert!(app.tick_scroll(monotonic_ns() + 500_000_000).0);
        assert!(app.charts().locate(point.0, point.1).is_none());
        assert_eq!(
            app.performance.inspected,
            if keyboard { selected } else { None }
        );
    }
}

#[test]
fn reduced_motion_updates_hover_and_keeps_keyboard_sample_through_finger_scroll() {
    let mut app = fixture();
    history(&mut app);
    app.switch(Hit::Performance);
    let hero = app.charts().hero;
    app.pointer = Some((hero.center().0, hero.bottom() - 3));
    app.inspect_graph();
    assert!(app.performance.inspected.is_some());
    app.graph_key(key::DOWN);
    assert_eq!(app.performance.inspected, None);
    app.graph_key(key::LEFT);
    let sample = app.performance.inspected.unwrap();
    app.graph_wheel(PointerEvent::Scroll {
        vertical: -96.,
        horizontal: 0.,
        source: ScrollSource::Finger,
        notches: (0., 0.),
        stop: (false, true),
        mods: Default::default(),
        time: 1,
    });
    assert_eq!(app.performance.inspected, Some(sample));
    app.inspect_graph();
    assert_ne!(app.performance.inspected, Some(sample));
}

#[test]
fn resizing_a_paused_graph_recomputes_pointer_sample() {
    let mut app = fixture();
    history(&mut app);
    app.paused = true;
    app.switch(Hit::Performance);
    let hero = app.charts().hero;
    app.pointer = Some((hero.right() - 3, hero.center().1));
    app.inspect_graph();
    assert!(app.performance.inspected.is_some());
    app.resize(Size::new(480, 380));
    assert!(app.performance.inspected.is_none());
}
