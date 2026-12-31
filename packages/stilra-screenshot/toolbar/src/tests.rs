use super::*;

#[test]
fn narrow_modes_leave_room_for_options() {
    for width in [240, 320, 400, 800] {
        let bounds = Rect::new(0, 0, width, 600);
        let toolbar = Toolbar::new(bounds, Controls::default(), Tool::Select, [116, 110, 142]);
        let items = toolbar.items();
        for (i, (rect, action)) in items.iter().enumerate() {
            assert!(rect.x >= 0 && rect.right() <= width);
            assert!(
                items[..i]
                    .iter()
                    .all(|(other, _)| rect.intersection(*other).is_empty())
            );
            assert!(toolbar.hit(rect.center()) == Some((i, *action)));
        }
    }
}

#[test]
fn style_traversal_includes_every_swatch_and_width_but_effects_only_offer_strength() {
    for tool in [Tool::Arrow, Tool::Blur] {
        let toolbar = Toolbar::new(
            Rect::new(0, 0, 800, 600),
            Controls {
                stage: Stage::Annotation,
                style: true,
                ..Default::default()
            },
            tool,
            [90; 3],
        );
        for action in (0..COLORS.len())
            .map(Action::Color)
            .chain((1..=12).map(Action::Width))
        {
            let index = toolbar.index(action);
            if tool.effect() && matches!(action, Action::Color(_)) {
                assert!(index.is_none());
            } else {
                assert!(index.is_some_and(|i| i < toolbar.len() && toolbar.at(i) == Some(action)));
            }
        }
    }
}
