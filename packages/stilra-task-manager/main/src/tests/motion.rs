use super::*;
use crate::{motion::Motion, performance::Metric};
use stilra_ui::interact::EASE_NS;

#[test]
fn view_reversal_preserves_fraction_and_stops_on_final_frame() {
    let mut app = fixture();
    app.motion = Motion::new(EASE_NS);
    assert!(!app.animate(0));
    assert_eq!(app.motion.selection(Hit::Card(Metric::Cpu), false), 0.);
    app.switch(Hit::Performance);
    assert!(app.animate(0));
    assert!(app.animate(EASE_NS / 2));
    assert_eq!(app.motion.selection(Hit::Performance, true), 0.5);
    app.switch(Hit::Processes);
    assert!(app.animate(EASE_NS / 2));
    assert_eq!(app.motion.selection(Hit::Performance, false), 0.5);
    assert!(!app.animate(EASE_NS * 2));
    assert_eq!(app.motion.selection(Hit::Processes, true), 1.);
    assert!(!app.animate(EASE_NS * 10));
}

#[test]
fn card_chevrons_reverse_with_the_selection_colors() {
    let mut app = fixture();
    let disk = Hit::Card(Metric::Disk);
    let gpu = Hit::Card(Metric::Gpu);
    app.motion = Motion::new(EASE_NS);
    app.switch(disk);
    app.animate(0);
    app.switch(gpu);
    assert!(app.animate(0));
    assert!(app.animate(EASE_NS / 2));
    assert_eq!(app.motion.selection(disk, false), 0.5);
    assert_eq!(app.motion.selection(gpu, true), 0.5);
    app.switch(disk);
    assert!(app.animate(EASE_NS / 2));
    assert_eq!(app.motion.selection(disk, true), 0.5);
    assert_eq!(app.motion.selection(gpu, false), 0.5);
    assert!(!app.animate(EASE_NS * 2));
    assert_eq!(app.motion.selection(disk, true), 1.);
    assert_eq!(app.motion.selection(gpu, false), 0.);
}

#[test]
fn reduced_motion_never_queues_an_extra_frame() {
    let mut app = fixture();
    app.motion = Motion::new(0);
    app.animate(0);
    app.hover = Hit::Card(Metric::Disk);
    app.switch(app.hover);
    assert!(!app.animate(1));
    assert_eq!(app.motion.selection(Hit::Card(Metric::Disk), true), 1.);
    assert_eq!(app.motion.sample(), 1.);
}

#[test]
fn selection_smoothing_survives_reorder_without_highlighting_reused_pid() {
    let mut app = fixture();
    app.motion = Motion::new(EASE_NS);
    app.animate(0);
    app.select(1, key::NONE);
    assert!(app.animate(0));
    let mut next = app.snapshot.clone();
    next.processes[1].cpu = Some(100.);
    app.received(next);
    assert!(app.animate(EASE_NS / 2));
    assert_eq!(app.motion.row(app.row(0).key, true), 0.5);
    assert_eq!(app.motion.row(app.row(1).key, false), 0.);
    let mut next = app.snapshot.clone();
    next.processes[0].key.start_ticks += 1;
    app.received(next);
    app.animate(EASE_NS);
    assert_eq!(app.motion.row(app.row(0).key, false), 0.);
}

#[test]
fn closing_menu_is_paint_only_and_reopening_reverses_the_fade() {
    let mut app = fixture();
    app.motion = Motion::new(EASE_NS);
    app.select(1, key::NONE);
    app.animate(0);
    app.open_menu(1, 200, 200);
    app.animate(0);
    app.animate(EASE_NS / 2);
    assert_eq!(app.motion.popup(false), 0.5);
    app.dismiss();
    assert!(app.menu.is_none());
    assert!(app.animate(EASE_NS / 2));
    assert!(app.motion.closing_menu.is_some());
    app.animate(EASE_NS);
    let at = app.motion.popup(false);
    assert_eq!(at, 0.25);
    app.open_menu(1, 200, 200);
    app.animate(EASE_NS);
    assert_eq!(app.motion.popup(false), at);
    assert!(app.motion.closing_menu.is_none());
    app.popup_action(Hit::Menu(Item::Details));
    app.animate(EASE_NS);
    assert!(!app.animate(EASE_NS * 2));
    assert!(app.motion.closing_menu.is_none());
    assert_eq!(app.motion.popup(true), 1.);
    app.dismiss();
    assert!(app.animate(EASE_NS * 2));
    assert!(!app.animate(EASE_NS * 3));
    assert!(app.motion.closing_dialog.is_none());
}

#[test]
fn graph_animation_keeps_inspection_exact_with_an_empty_filtered_table() {
    use crate::metrics::{DetailPoint, Point};
    use std::{sync::Arc, time::Duration};

    let mut app = fixture();
    app.filter = 3;
    app.rebuild(true);
    assert!(app.visible.is_empty());
    app.motion = Motion::new(EASE_NS * 2);
    app.switch(Hit::Performance);
    app.animate(0);
    let mut sample = app.snapshot.clone();
    sample.history = vec![Point::default(); 2];
    let detail = &mut sample.detail;
    detail.history.push(detail.current.clone());
    detail.current = Arc::new(DetailPoint {
        at: Duration::from_secs(2),
        ..Default::default()
    });
    detail.history.push(detail.current.clone());
    app.received(sample);
    assert!(app.animate(0));
    let halfway = 1_000_000_000;
    assert!(app.animate(halfway));
    assert_eq!(app.motion.sample(), 0.5);
    app.performance.inspected = Some(Duration::ZERO);
    assert!(!app.animate(halfway));
    assert_eq!(app.motion.sample(), 1.);
    app.switch(Hit::Processes);
    assert!(app.animate(halfway));
    assert!(!app.animate(halfway + 3 * EASE_NS));
}

#[test]
fn hover_retargets_without_a_jump_and_stops_painting() {
    let mut app = fixture();
    app.motion = Motion::new(EASE_NS);
    let hit = Hit::Row(2);
    app.hover = hit;
    assert!(app.animate(0));
    assert!(app.animate(40_000_000));
    let before = app.motion.tint(hit, app.hover == hit, false);
    assert!(before > 0. && before < 0.65);
    app.hover = Hit::None;
    assert!(app.animate(40_000_000));
    assert_eq!(app.motion.tint(hit, app.hover == hit, false), before);
    assert!(!app.animate(EASE_NS));
    assert_eq!(app.motion.tint(hit, app.hover == hit, false), 0.);
}

#[test]
fn refresh_does_not_glide_across_a_pause_or_a_replaced_interval() {
    use crate::metrics::{DetailPoint, Point};
    use std::{sync::Arc, time::Duration};

    let mut app = fixture();
    app.motion = Motion::new(EASE_NS);
    app.animate(0);
    for (time, previous) in [(25, 0), (27, 24)] {
        let point = |s| {
            Arc::new(DetailPoint {
                at: Duration::from_secs(s),
                ..Default::default()
            })
        };
        let mut sample = app.snapshot.clone();
        sample.history = vec![Point::default(); 2];
        sample.detail.current = point(time);
        sample.detail.history = vec![point(previous), sample.detail.current.clone()];
        app.received(sample);
        assert!(!app.animate(time * EASE_NS));
        assert_eq!(app.motion.sample(), 1.);
    }
}

#[test]
fn scroll_indicator_holds_without_frames_retriggers_and_stops() {
    const MS: u64 = 1_000_000;
    let mut app = fixture();
    app.motion = Motion::new(120 * MS);
    app.animate(0);
    app.reveal(19);
    assert!(!app.animate(MS));
    assert_eq!(app.motion.scroll_alpha, 1.);
    assert_eq!(app.motion.scroll_until, Some(651 * MS));
    assert!(!app.animate(600 * MS));
    assert!(app.animate(771 * MS));
    assert_eq!(app.motion.scroll_alpha, 0.5);
    app.reveal(0);
    assert!(!app.animate(772 * MS));
    assert_eq!(app.motion.scroll_alpha, 1.);
    assert!(app.animate(1422 * MS));
    assert!(!app.animate(1662 * MS));
    assert_eq!(app.motion.scroll_alpha, 0.);
    assert_eq!(app.motion.scroll_until, None);
    app.reveal(19);
    app.animate(1670 * MS);
    app.switch(Hit::Performance);
    app.animate(1680 * MS);
    assert_eq!(app.motion.scroll_alpha, 0.);
    assert_eq!(app.motion.scroll_until, None);
}

#[test]
fn reduced_motion_scroll_indicator_hides_on_one_deadline_for_wheel_finger_and_keys() {
    use stilra_app::{
        ui::Text,
        wl::seat::{PointerEvent, ScrollSource},
    };
    let mut text = Text::hermetic();
    for graph in [false, true] {
        let mut app = fixture();
        if graph {
            app.switch(Hit::Performance);
        }
        app.pointer = Some(app.layout.list.center());
        app.animate(0);
        for source in [ScrollSource::Wheel, ScrollSource::Finger] {
            app.pointer_event(
                PointerEvent::Scroll {
                    vertical: 10.,
                    horizontal: 0.,
                    source,
                    notches: (0., 0.),
                    stop: (false, false),
                    mods: Default::default(),
                    time: 1,
                },
                &mut text,
            );
            assert!(!app.animate(1));
            assert_eq!(app.motion.scroll_alpha, 1.);
            assert!(!app.animate(650_000_001));
            assert_eq!(app.motion.scroll_alpha, 0.);
            assert_eq!(app.motion.scroll_until, None);
        }
        press(&mut app, key::END, key::NONE);
        assert!(!app.animate(900_000_000));
        assert_eq!(app.motion.scroll_alpha, 1.);
    }
}

#[test]
fn fading_scrollbar_forces_full_repaint_during_row_hover() {
    let mut app = fixture();
    app.motion = Motion::new(EASE_NS);
    app.animate(0);
    app.reveal(19);
    app.animate(1);
    let start = app.motion.scroll_until.unwrap();
    app.hover = Hit::Row(19);
    assert!(app.animate(start + 1));
    assert!(app.motion.row_fades.is_empty());
    assert!(!app.motion.graphs_only);
}

#[test]
fn returning_selection_has_tint_on_first_frame() {
    for delay in [EASE_NS / 2, EASE_NS] {
        let mut app = fixture();
        app.motion = Motion::new(EASE_NS);
        app.select(0, key::NONE);
        let id = app.row(0).key;
        app.animate(0);
        app.scroll.jump_to_row(19);
        assert!(!app.scroll.visible().any(|i| i == 0));
        app.animate(EASE_NS);
        app.animate(EASE_NS + delay);
        app.scroll.jump_to_row(0);
        app.animate(EASE_NS + delay + 1);
        assert_eq!(app.motion.row(id, true), 1.);
    }
}
