use super::*;
use stilra_app::{
    ui::{Scale, Shapes, Theme, Widgets},
    wl::KeyMods,
};

fn prompt() -> Password {
    Password::new("alex".into(), "studio")
}

fn key(sym: u32) -> KeyEvent {
    KeyEvent {
        key: 0,
        sym,
        text: None,
        mods: KeyMods::NONE,
        repeated: false,
    }
}

fn type_text(dialog: &mut Password, text: &str) {
    for ch in text.chars() {
        assert!(
            dialog
                .key(KeyEvent {
                    text: Some(ch),
                    ..key(ch as u32)
                })
                .is_none()
        );
    }
}

#[test]
fn confirmation_moves_one_secret_then_requires_fresh_input_after_denial() {
    let mut dialog = prompt();
    type_text(&mut dialog, "one λ");
    dialog.key(key(bindings::ENTER));
    assert_eq!(dialog.focus.stop(), CONFIRM);
    type_text(&mut dialog, "one ");
    assert!(dialog.error().is_none());
    assert!(dialog.key(key(bindings::ENTER)).is_none());
    assert!(dialog.error().is_some());
    assert_eq!(dialog.focus.stop(), CONFIRM);
    type_text(&mut dialog, "λ");
    assert!(dialog.valid());
    let Some(Decision::Submit(input)) = dialog.key(key(bindings::ENTER)) else {
        panic!("matching passwords should submit");
    };
    assert!(input.text() == "one λ");
    assert!(dialog.fields.iter().all(TextEdit::is_empty));
    assert!(dialog.key(key(bindings::ENTER)).is_none());
    assert!(dialog.key(key(bindings::ESC)).is_none());
    dialog.failed("Cancelled.");
    assert_eq!(dialog.error(), Some("Cancelled."));
    assert!(!dialog.valid());
    assert_eq!(dialog.focus.stop(), NEW);
    type_text(&mut dialog, "x");
    assert!(dialog.error().is_none());
    assert!(matches!(
        dialog.key(key(bindings::ESC)),
        Some(Decision::Cancel)
    ));
    assert!(dialog.fields.iter().all(TextEdit::is_empty));
}

#[test]
fn blocked_mismatched_and_overlong_values_never_submit() {
    let mut dialog = prompt();
    dialog.protected = false;
    type_text(&mut dialog, "ignored");
    assert!(dialog.fields.iter().all(TextEdit::is_empty));
    dialog.protected = true;
    type_text(&mut dialog, "first");
    dialog.key(key(bindings::TAB));
    type_text(&mut dialog, "other");
    assert!(dialog.error().is_some());
    assert!(!dialog.valid());
    dialog.key(key(bindings::TAB));
    assert_eq!(dialog.focus.stop(), CANCEL);
    dialog.key(key(bindings::TAB));
    assert_eq!(dialog.focus.stop(), NEW);
    dialog.blur();
    assert!(dialog.fields.iter().all(TextEdit::is_empty));
    for field in &mut dialog.fields {
        field.replace(&"λ".repeat(PASSWORD_BYTES / 2 + 1));
    }
    assert!(dialog.error().is_some());
    assert!(!dialog.valid());
    assert!(dialog.activate(SUBMIT).is_none());
}

#[test]
fn identical_masked_pixels_and_matching_pointer_targets_at_each_scale() {
    let mut text = Text::new("Inter", "monospace");
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = Rect::new(0, 0, 488, 420);
        let raster = bounds.scaled(scale).raster();
        let card = modal(bounds);
        let mut previous = None;
        for value in ["abcdef", "UVWXYZ"] {
            let mut dialog = prompt();
            for edit in &mut dialog.fields {
                edit.replace(value);
            }
            let mut pixels = vec![0xff20242c; (raster.width * raster.height) as usize];
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                bounds,
                scale,
                |b| dialog.paint(b, bounds),
            );
            if let Some(other) = previous {
                assert!(pixels == other, "masked text must not affect pixels");
            }
            previous = Some(pixels);
            let mut click = |rect: Rect, pressed| {
                let (x, y) = rect.center();
                dialog.pointer(
                    &mut text,
                    bounds,
                    PointerEvent::Button {
                        button: BUTTON_LEFT,
                        pressed,
                        x: x.into(),
                        y: y.into(),
                    },
                )
            };
            let confirm = field(card, CONFIRM).input().offset(0, 4);
            assert!(matches!(click(confirm, true).0, PointerHit::Text));
            click(confirm, false);
            assert!(click(card.buttons()[1], true).2.is_none());
            assert!(matches!(
                click(card.buttons()[1], false).2,
                Some(Decision::Submit(_))
            ));
        }
    }
}

#[test]
fn stationary_pointer_tracks_submission_without_changing_focus() {
    let mut dialog = prompt();
    let bounds = Rect::new(0, 0, 640, 420);
    let (x, y) = modal(bounds).buttons()[1].center();
    let hovered = |p: &mut Password| p.retarget(bounds, x.into(), y.into()).action().is_some();
    assert!(!hovered(&mut dialog));
    for edit in &mut dialog.fields {
        edit.replace("sample");
    }
    assert!(hovered(&mut dialog));
    assert_eq!(dialog.focus.stop(), NEW);
    assert!(matches!(dialog.activate(SUBMIT), Some(Decision::Submit(_))));
    assert!(!hovered(&mut dialog));
}
