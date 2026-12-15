use super::*;
use crate::{Scale, Shapes, Theme, Widgets};

fn render(row: PropertyRow<'_>, text: &mut Text, state: State, scale: Scale) -> (Rect, Vec<u32>) {
    let area = row.rect.scaled(scale);
    let mut pixels = vec![0; (area.width * area.height) as usize];
    let target = Widgets::new(text, &Theme::default(), &mut Shapes::default()).draw(
        &mut pixels,
        row.rect,
        scale,
        |b| row.paint(b, state),
    );
    (target, pixels)
}

#[test]
fn property_copy_affordance_and_result_leave_values_in_place() {
    let mut text = Text::new("Inter", "monospace");
    for width in [284, 364] {
        let area = Rect::new(0, 0, width, 36);
        for row in [
            PropertyRow::new(area, "Network ID", "8056c2e21c000001", 0).icon(IconKind::Ethernet),
            PropertyRow::new(area, "DNS", "94.140.14.14, 94.140.15.15", 1),
        ] {
            let target = row.target(&mut text);
            assert_eq!(target.right(), area.right());
            assert_eq!(target.height, 28);
            assert!(target.x > 0);
            for units in [120, 138, 240] {
                let scale = Scale::from_units(units);
                assert_stable_value(row, &mut text, target, scale);
            }
        }
    }
}

#[test]
fn property_targets_stay_inside_short_rows_and_settings_value_columns() {
    let mut text = Text::new("Inter", "monospace");
    let path = "/home/person/Desktop/Projects/sample-document.txt";
    let area = Rect::new(11, 5, 240, 100);
    let group = SettingsGroup::new(area, 1);
    let row = group.property(0, "Path", path, 1).path();
    let bounds = group.row(0);
    let target = row.target(&mut text);
    assert_eq!(target.right(), bounds.right());
    assert!(target.x >= bounds.x + bounds.width / 3);
    for height in [20, 24] {
        let rect = Rect::new(23, 8, 92, height);
        let value = PropertyRow::value(rect, path, 7).value_style(Style::new(13, 400));
        assert_eq!(value.target(&mut text), rect);
        let disabled = State {
            disabled: true,
            hover: true,
            ..State::default()
        };
        assert!(render(value, &mut text, disabled, Scale::ONE).0.is_empty());
        assert!(PropertyRow::value(rect, "", 7).target(&mut text).is_empty());
    }
}

#[test]
fn property_feedback_distinguishes_confirmed_status_and_failure_from_neutral_values() {
    let mut theme = Theme::default();
    let focus = theme.focus;
    assert_eq!(theme.positive(), Rgba::from_u32(0x85cda3ff));
    assert_ne!(theme.positive(), theme.text2);
    assert_ne!(theme.error_text(), theme.positive());
    theme.popover = Rgba::opaque(245, 245, 245);
    assert_eq!(theme.positive(), Rgba::from_u32(0x185d3dff));
    assert_eq!(theme.focus, focus);
    assert_eq!(CopyFeedback::from(false), CopyFeedback::Failed);
    assert_eq!(CopyFeedback::from(true), CopyFeedback::Copied);
}

fn assert_stable_value(row: PropertyRow<'_>, text: &mut Text, target: Rect, scale: Scale) {
    let (_, idle) = render(row, text, State::default(), scale);
    let hover = State {
        hover: true,
        ..State::default()
    };
    let focus = State {
        focus: true,
        ..State::default()
    };
    let mut previous = idle.clone();
    for (state, result) in [
        (hover, CopyFeedback::Idle),
        (focus, CopyFeedback::Idle),
        (focus, CopyFeedback::from(true)),
        (focus, CopyFeedback::from(false)),
    ] {
        let (hit, pixels) = render(row.feedback(result), text, state, scale);
        assert_eq!(hit, target);
        assert!(pixels != previous);
        let stride = row.rect.scaled(scale).width as usize;
        let first = scale.physical(target.x) as usize;
        let value = target.inset(4).scaled(scale);
        let left = scale.physical(target.x + 26) as usize;
        for (y, (before, after)) in idle
            .chunks_exact(stride)
            .zip(pixels.chunks_exact(stride))
            .enumerate()
        {
            assert_eq!(&before[..first], &after[..first]);
            if state.focus && (value.y..value.bottom()).contains(&(y as i32)) {
                let end = value.right() as usize;
                assert_eq!(&before[left..end], &after[left..end]);
            }
        }
        previous = pixels;
    }
}

#[test]
fn settings_property_keeps_full_path_and_separate_button_target() {
    let area = Rect::new(0, 0, 380, 68);
    let group = SettingsGroup::new(area, 1).pointer_tint(0.7);
    let path = "/home/person/Projects/An unusually long path/Documents/results";
    let row = group.property(0, "Folder", path, 12).path().button("Open");
    let mut text = Text::new("Inter", "monospace");
    let target = row.target(&mut text);
    let button = group.button(0);
    assert_eq!(target.right() + 8, button.x);
    assert_eq!(row.source(), path);
    let mut reference = vec![0; (area.width * area.height) as usize];
    let mut actual = reference.clone();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    widgets.draw(&mut reference, area, Scale::ONE, |b| {
        group.path(b, 0, "Folder", path, Some("Open"))
    });
    widgets.draw(&mut actual, area, Scale::ONE, |b| {
        let hit = row.paint(
            b,
            State {
                focus: true,
                ..State::default()
            },
        );
        assert_eq!(hit, target);
    });
    let stride = area.width as usize;
    for (old, new) in reference
        .chunks_exact(stride)
        .zip(actual.chunks_exact(stride))
    {
        assert_eq!(&old[button.x as usize..], &new[button.x as usize..]);
    }
}
