mod scroll;
use super::*;
#[test]
fn performance_tab_excludes_process_shortcuts_and_preserves_selection() {
    let mut app = fixture();
    app.select(3, key::NONE);
    let (x, y) = app.layout.row(3).center();
    assert_eq!(app.hit(x, y), Hit::Row(3));
    press(&mut app, key::TAB, key::CTRL);
    assert!(!matches!(app.hit(x, y), Hit::Row(_)));
    press(&mut app, key::DELETE, key::NONE);
    assert!(app.dialog.is_none());
    press(&mut app, 97, key::CTRL);
    assert_eq!(app.count(), 1);
    press(&mut app, key::TAB, key::CTRL);
    assert!(app.selected(3));
}

use crate::performance::Metric;
use metrics::{DetailPoint, gpu::GpuSample};
use std::{sync::Arc, time::Duration};
use stilra_app::{
    ui::Text,
    wl::{BUTTON_LEFT, PointerEvent},
};

fn history(app: &mut App) {
    let mut snapshot = app.snapshot.clone();
    snapshot.detail.history = (0..=450)
        .map(|i| {
            Arc::new(DetailPoint {
                at: Duration::from_secs(i * 2),
                cores: (0..128).map(|j| (j, Some(f64::from(j % 100)))).collect(),
                gpus: ["one", "two"]
                    .into_iter()
                    .map(|name| GpuSample {
                        id: name.into(),
                        name: name.into(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
        })
        .collect();
    snapshot.detail.current = snapshot.detail.history.last().unwrap().clone();
    app.received(snapshot);
}

#[test]
fn graph_time_ranges_hover_keyboard_and_pause_use_actual_timestamps() {
    let mut app = fixture();
    history(&mut app);
    app.switch(Hit::Performance);
    let mut text = Text::new("Inter", "Noto Sans Mono");
    for (range, seconds) in [60, 300, 900].into_iter().enumerate() {
        let charts = app.charts();
        let (x, y) = charts.ranges[range].center();
        assert_eq!(app.hit(x, y), Hit::TimeRange(range));
        app.focus = Hit::TimeRange(range);
        press(&mut app, key::ENTER, key::NONE);
        let sample = 900 - seconds / 2;
        let (x, y) = charts.hero.center();
        app.pointer_event(
            PointerEvent::Move {
                x: x.into(),
                y: y.into(),
            },
            &mut text,
        );
        assert_eq!(app.performance.inspected, Some(Duration::from_secs(sample)));
        press(&mut app, key::LEFT, key::NONE);
        assert_eq!(
            app.performance.inspected,
            Some(Duration::from_secs(sample - 2))
        );
        press(&mut app, key::ESC, key::NONE);
        assert!(app.performance.inspected.is_none() && app.performance.active);
        assert_eq!(
            app.performance.history(&app.snapshot.detail).len(),
            (seconds / 2 + 1) as usize
        );
    }
    app.focus = Hit::Pause;
    press(&mut app, 32, key::NONE);
    assert!(app.paused);
    press(&mut app, 102, key::CTRL);
    assert_eq!(app.focus, Hit::Search);
    assert!(app.paused && !app.performance.active);
}

#[test]
fn controls_reach_every_resource_and_last_processor_fits_at_all_sizes() {
    let mut app = fixture();
    history(&mut app);
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let button = |pressed, x: i32, y: i32| PointerEvent::Button {
        button: BUTTON_LEFT,
        pressed,
        x: x.into(),
        y: y.into(),
    };
    for (w, h) in [
        (480, 380),
        (560, 620),
        (690, 490),
        (762, 580),
        (828, 650),
        (1120, 776),
        (1800, 1024),
    ] {
        app.resize(Size::new(w, h));
        app.switch(Hit::Processes);
        let layout = app.layout;
        let (x, y) = layout.cards[0].center();
        let (other_x, _) = layout.cards[1].center();
        app.pointer_event(button(true, x, y), &mut text);
        app.pointer_event(button(false, other_x, y), &mut text);
        assert!(!app.performance.active);
        app.pointer_event(button(true, x, y), &mut text);
        app.pointer_event(button(false, x, y), &mut text);
        assert!(app.performance.active);
        for (metric, area) in Metric::ALL.into_iter().zip(app.charts().resources) {
            let (x, y) = area.center();
            assert_eq!(app.hit(x, y), Hit::Card(metric));
            app.pointer_event(button(true, x, y), &mut text);
            app.pointer_event(button(false, x, y), &mut text);
            assert_eq!(app.performance.metric, metric);
        }
        let (x, y) = app.charts().subtitle.center();
        assert_eq!(app.hit(x, y), Hit::NextGpu);
        app.pointer_event(button(true, x, y), &mut text);
        app.pointer_event(button(false, x, y), &mut text);
        assert_eq!(
            app.performance.gpu(&app.snapshot.detail).unwrap().name,
            "two"
        );
        app.switch(Hit::NextGpu);
        app.switch(Hit::Card(Metric::Cpu));
        let charts = app.charts();
        assert!(charts.hero.bottom() + 40 <= charts.viewport.bottom());
        let cores = &charts.sections[1];
        assert_eq!(cores.count, 128);
        let last = cores.cell(127);
        assert!(last.y > charts.viewport.bottom());
        app.performance.offset = last.bottom() - charts.viewport.bottom();
        let after = app.charts();
        assert_eq!(after.max_scroll, charts.max_scroll);
        let cell = after.sections[1].cell(127);
        let (x, y) = cell.center();
        assert!(after.locate(x, y).is_some());
        assert_eq!(after.resources, charts.resources);
        assert_eq!(after.heading, charts.heading);
        assert_eq!(app.hit(x, y), Hit::None);
    }
}

#[test]
fn summary_cards_open_matching_graphs_and_return_to_filtered_scrolled_processes() {
    let mut app = fixture();
    app.filter = 1;
    app.rebuild(true);
    app.select(15, key::NONE);
    app.reveal(15);
    let initial = app.scroll.first();
    assert!(initial > 0);
    let mut text = Text::new("Inter", "Noto Sans Mono");
    for (metric, area) in Metric::ALL.into_iter().zip(app.layout.cards) {
        assert!(!area.is_empty());
        let (x, y) = area.center();
        for pressed in [true, false] {
            app.pointer_event(
                PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed,
                    x: x.into(),
                    y: y.into(),
                },
                &mut text,
            );
        }
        assert!(app.performance.active);
        assert_eq!(app.performance.metric, metric);
        let (x, y) = app.layout.processes.center();
        assert_eq!(app.hit(x, y), Hit::Processes);
        for pressed in [true, false] {
            app.pointer_event(
                PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed,
                    x: x.into(),
                    y: y.into(),
                },
                &mut text,
            );
        }
        assert!(!app.performance.active);
        assert_eq!(app.filter, 1);
        assert!(app.selected(15));
        assert_eq!(app.scroll.first(), initial);
    }
    app.resize(Size::new(860, 650));
    assert!(!app.layout.cards[4].is_empty());
    assert_eq!(app.layout.cards[4].right(), 860 - app.layout.edge);
}

#[test]
fn resource_targets_and_search_stay_put_and_return_to_the_filtered_table() {
    let mut app = fixture();
    let mut text = Text::new("Inter", "Noto Sans Mono");
    for (width, height) in [(480, 380), (690, 530), (860, 650), (1120, 776)] {
        app.resize(Size::new(width, height));
        app.filter = 1;
        app.rebuild(true);
        app.select(15, key::NONE);
        app.reveal(15);
        let first = app.scroll.first();
        let controls = app.layout;
        for (metric, card) in Metric::ALL.into_iter().zip(controls.cards) {
            assert!(!card.is_empty());
            let (x, y) = card.center();
            assert_eq!(app.hit(x, y), Hit::Card(metric));
            app.switch(Hit::Card(metric));
            assert_eq!(app.hit(x, y), Hit::Card(metric));
            let (x, y) = controls.search.center();
            assert_eq!(app.hit(x, y), Hit::Search);
            press(&mut app, key::ESC, key::NONE);
            assert!(!app.performance.active);
            assert_eq!(app.focus, Hit::Card(metric));
            assert_eq!(app.scroll.first(), first);
            assert!(app.selected(15));
        }
        press(&mut app, key::TAB, key::CTRL);
        let (x, y) = controls.search.center();
        for pressed in [true, false] {
            app.pointer_event(
                PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed,
                    x: x.into(),
                    y: y.into(),
                },
                &mut text,
            );
        }
        assert!(!app.performance.active);
        assert_eq!(app.focus, Hit::Search);
        assert_eq!(app.filter, 1);
    }
}

#[test]
fn shared_gutters_align_the_card_row_toolbar_and_graph_at_every_scale() {
    use stilra_ui::Scale;
    for (width, height) in [
        (480, 380),
        (590, 576),
        (690, 650),
        (860, 600),
        (960, 680),
        (1120, 776),
    ] {
        let app = App::new(Size::new(width, height));
        let layout = app.layout;
        let graphs = app.charts();
        let top = layout.search.center().1 * 2;
        for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
            let at = |value| scale.physical(value);
            let left = at(layout.cards[0].x);
            let right = at(layout.cards[4].right());
            for area in [
                layout.filters[0],
                layout.columns[0],
                graphs.processes,
                graphs.viewport,
            ] {
                assert_eq!(area.scaled(scale).x, left, "{width}, {scale:?}");
            }
            for area in [layout.end, layout.close, graphs.ranges[2], graphs.viewport] {
                assert_eq!(area.scaled(scale).right(), right, "{width}, {scale:?}");
            }
            let gap = at(layout.cards[0].y) - at(top);
            for area in [
                layout.filters[0],
                layout.details,
                layout.end,
                graphs.processes,
                graphs.ranges[0],
            ] {
                let button = area.scaled(scale);
                assert!((button.y - at(layout.cards[0].bottom())).abs_diff(gap) <= 1);
                assert!((at(layout.header.y) - button.bottom()).abs_diff(gap) <= 1);
            }
        }
    }
}
