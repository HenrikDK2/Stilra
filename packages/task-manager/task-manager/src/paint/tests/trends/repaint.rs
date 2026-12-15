use super::*;

#[test]
fn graph_repaint_matches_full_frame_after_resize_and_popup_input() {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let mut app = crate::tests::fixture();
    app.motion = Motion::new(120_000_000);
    append(&mut app, 0, Some(12.));
    append(&mut app, 2, Some(42.));
    app.animate(0);
    plot(&mut app, Scale::ONE);
    append(&mut app, 4, Some(75.));
    app.animate(SECOND * 2);
    for (i, units) in [120, 138, 240].into_iter().enumerate() {
        let scale = Scale::from_units(units);
        app.resize(Size::new(481 + i as u32 * 97, 383 + i as u32 * 127));
        if i == 0 {
            app.hover = Hit::Card(crate::performance::Metric::Cpu);
        } else if i == 1 {
            app.open_menu(2, 20, 32);
        } else if i == 2 {
            app.dismiss();
            app.switch(Hit::Performance);
        }
        assert!(app.animate(SECOND * 2 + (i as u64 + 1) * 160_000_000));
        let layout = app.layout;
        let mut render = |app: &mut App, area: Rect| {
            let size = area.scaled(scale);
            let mut pixels = vec![0; (size.width * size.height) as usize];
            widgets.draw(&mut pixels, area, scale, |brush| draw(brush, app, &layout));
            pixels
        };
        let full = render(&mut app, layout.bounds);
        let regions = graph_regions(&app);
        assert!(!regions[0].is_empty());
        assert_eq!(!regions[1].is_empty(), app.performance.active);
        for damage in regions.into_iter().filter(|r| !r.is_empty()) {
            let physical = damage.scaled(scale);
            let mut partial = vec![0; (physical.width * physical.height) as usize];
            frame(&mut widgets, &mut partial, damage, scale, &mut app);
            let stride = layout.bounds.scaled(scale).width as usize;
            assert_eq!(physical.width as usize, stride);
            let start = stride * physical.y as usize;
            assert!(partial == full[start..start + partial.len()], "{scale:?}");
        }
    }
}

#[test]
fn hover_and_last_graph_tick_repair_nonadjacent_rows() {
    use stilra_ui::interact::EASE_NS;
    let mut app = crate::tests::fixture();
    app.motion = Motion::new(EASE_NS);
    app.resize(Size::new(700, 600));
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let scale = Scale::from_units(138);
    let layout = app.layout;
    let size = layout.bounds.scaled(scale);
    let mut displayed = vec![0; (size.width * size.height) as usize];
    append(&mut app, 2, Some(0.2));
    append(&mut app, 4, Some(0.5));
    app.animate(0);
    widgets.draw(&mut displayed, layout.bounds, scale, |brush| {
        draw(brush, &mut app, &layout)
    });
    append(&mut app, 6, Some(0.1));
    let mut rows = Rect::default();
    for (tick, hover) in [
        (1, Hit::None),
        (1_900_000_000, Hit::Row(0)),
        (1_950_000_000, Hit::Row(4)),
        (2_000_000_001, Hit::None),
        (2_500_000_000, Hit::None),
    ] {
        rows = rows.union(crate::runtime::hover_rows(&layout, app.hover, hover));
        app.hover = hover;
        app.animate(tick);
        let plot = graph_regions(&app)[0];
        let mut current = vec![0; displayed.len()];
        assert!(
            widgets
                .draw(&mut current, layout.bounds, scale, |brush| draw(
                    brush, &mut app, &layout
                ))
                .is_empty()
        );
        if tick == 1 {
            displayed = current;
            continue;
        }
        let damage =
            crate::runtime::hover_damage(layout.bounds, rows, Rect::default(), Rect::default());
        rows = app.motion.row_fades;
        if tick == 2_000_000_001 {
            assert!(!plot.is_empty());
        }
        for area in [damage, plot] {
            let r = area.scaled(scale);
            for y in r.y..r.bottom() {
                let start = (y * size.width + r.x) as usize;
                let range = start..start + r.width as usize;
                displayed[range.clone()].copy_from_slice(&current[range]);
            }
        }
        assert!(displayed == current, "stale pixels at {tick}");
    }
}

#[test]
fn uniform_backdrop_preserves_glass_tooltip_and_partial_pixels() {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let mut theme = Theme::default();
    theme.popover.alpha = 146;
    let mut app = crate::tests::fixture();
    app.filter = 1;
    app.snapshot.processes[0].name = "Long application name ".repeat(9);
    app.rebuild(true);
    app.resize(Size::new(481, 401));
    app.hover = Hit::Row(0);
    let layout = app.layout;
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        for frost in [false, true] {
            for area in [layout.bounds, layout.list] {
                let physical = area.scaled(scale);
                let mut expected = vec![0; (physical.width * physical.height) as usize];
                shapes.begin_frost(frost);
                let tip = Widgets::new(&mut text, &theme, &mut shapes).draw(
                    &mut expected,
                    area,
                    scale,
                    |brush| draw(brush, &mut app, &layout),
                );
                if area == layout.bounds {
                    assert!(!tip.is_empty());
                }
                let glass = shapes.frost_shapes().to_vec();
                assert_eq!(glass.contains(&(layout.bounds, 0)), frost);
                let mut actual = vec![u32::MAX; expected.len()];
                shapes.begin_frost(frost);
                let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
                assert_eq!(frame(&mut widgets, &mut actual, area, scale, &mut app), tip);
                assert_eq!(shapes.frost_shapes(), glass);
                assert!(actual == expected, "{units} {frost} {area:?}");
            }
        }
    }
}

#[test]
fn task_window_uses_one_layer_of_the_application_tint() {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let mut theme = Theme::default();
    let mut app = crate::tests::fixture();
    let corner = Rect::new(0, 0, 1, 1);
    for (supported, frost, alpha) in [(true, true, 230), (false, true, 255), (true, false, 255)] {
        theme.frost = frost;
        shapes.begin_frost(supported);
        let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
        let mut pixel = [0];
        frame(&mut widgets, &mut pixel, corner, Scale::ONE, &mut app);
        let color = Rgba {
            alpha,
            ..theme.window_glass()
        };
        assert_eq!(pixel[0], color.premultiplied_argb());
        assert_eq!(
            shapes.frost_shapes().contains(&(app.layout.bounds, 0)),
            supported && frost
        );
    }
}
