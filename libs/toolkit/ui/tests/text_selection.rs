//! Replacing selected text with the pointer, keyboard and clipboard.
use stilra_font::FontIndex;
use stilra_ui::{
    FieldPointer, Painter, Rect, Scale, Shapes, Text, TextEdit, Theme,
    widgets::{CAPTION_LINE, CAPTION_STYLE, TextField},
};

#[test]
fn double_click_on_last_letter_replaces_the_word() {
    let index = FontIndex::discover();
    let Some(path) = ["Inter", "Noto Sans", "DejaVu Sans", "FreeSans"]
        .into_iter()
        .find_map(|family| index.resolve(family, "Regular"))
    else {
        eprintln!("no system font");
        return;
    };
    let path = path.to_string_lossy();
    let mut text = Text::new(&path, &path);
    let theme = Theme::default();
    let mut shapes = Shapes::default();
    let mut pixels = vec![0; 320 * 40];
    let mut painter = Painter::new(&mut pixels, (320, 40), 1, &mut shapes);
    let bounds = Rect::new(0, 0, 320, CAPTION_LINE + 6);

    for wrapped in [false, true] {
        let mut edit = TextEdit::new("snow.txt".into(), 0);
        let mut brush = painter.widgets(&mut text, &theme);
        if wrapped {
            edit.paint_wrapped(&mut brush, bounds, true);
        } else {
            TextField::new(bounds)
                .rounded(0, 0)
                .style(CAPTION_STYLE)
                .paint(&mut brush, &edit, true);
        }
        let mut width = |s| {
            text.label(s, CAPTION_STYLE, CAPTION_LINE, Scale::ONE)
                .expect("caption")
                .advance()
        };
        let origin = if wrapped {
            (bounds.width - width(edit.value())) / 2
        } else {
            0
        };
        let x = origin + width("snow") - 1;

        for time in [0, 100_000_000] {
            assert!(edit.pointer(&mut text, FieldPointer::Press { x, y: 8 }, time));
            edit.pointer(&mut text, FieldPointer::Release, time);
        }
        edit.replace("sun");
        assert_eq!(edit.value(), "sun.txt", "wrapped={wrapped}");
    }
}

#[test]
fn oversized_first_character_preserves_the_selection() {
    let full = "a".repeat(4096);
    let mut edit = TextEdit::new(full.clone(), 1);
    let stale = edit.begin_paste();
    edit.insert('é');
    assert!(!edit.finish_paste_text(stale, "b"));
    assert_eq!(edit.value(), full);
    assert_eq!(edit.selection(), 0..1);

    let paste = edit.begin_paste();
    assert!(!edit.finish_paste_text(paste, "本"));
    assert_eq!(edit.value(), full);
    assert_eq!(edit.selection(), 0..1);

    edit.arrow(true, false, true);
    let paste = edit.begin_paste();
    assert!(edit.finish_paste_text(paste, "é本"));
    assert_eq!(edit.value(), format!("é{}", &full[2..]));
    edit.backspace();
    assert_eq!(edit.value(), &full[2..]);
}
