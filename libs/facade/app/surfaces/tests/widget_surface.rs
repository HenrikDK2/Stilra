#![cfg(feature = "ui")]

use stilra_app_surfaces::{
    ui::{Rect, Shapes, Text, Theme, widgets::Widgets},
    wl::Scale,
};

#[test]
fn window_color_matches_window_paint_and_frost_silhouette() {
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let mut theme = Theme::default();
    let full = Rect::new(0, 0, 107, 69);
    let clip = Rect::new(5, 64, 102, 5);
    for alpha in [0, 1, 128, 254, 255] {
        let mut glass = theme.glass;
        glass.alpha = alpha;
        assert!(theme.set("glass", glass));
        for frost in [false, true] {
            theme.frost = frost;
            for (supported, translucent) in
                [(false, false), (false, true), (true, false), (true, true)]
            {
                let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
                for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
                    let area = clip.scaled(scale);
                    let mut pixels = vec![0; (area.width * area.height) as usize];
                    widgets.begin_frost(supported);
                    widgets.draw(&mut pixels, clip, scale, |brush| {
                        brush.window_background(full, translucent);
                    });
                    let expected = widgets.frost_shapes().to_vec();
                    widgets.begin_frost(supported);
                    let resolved = widgets.window_color(full, translucent);
                    let active = supported && frost && translucent && alpha < 255;
                    assert_eq!(resolved.alpha, if active { alpha } else { 255 });
                    assert_eq!(expected.len(), usize::from(active));
                    let color = resolved.premultiplied_argb();
                    assert!(pixels.iter().all(|pixel| *pixel == color));
                    assert_eq!(widgets.frost_shapes(), expected);
                }
            }
        }
    }
}
