//! Every wrapped caption line draws whole inside the width it was wrapped for.

use stilra_scale::Scale;
use stilra_ui::widgets::{CAPTION_LINE, CAPTION_STYLE, wrap_lines};
use stilra_ui::{Rect, Text};

#[test]
fn wrapped_lines_draw_without_ellipsis_inside_their_width() {
    let mut text = Text::hermetic();
    let names = [
        "stilra-profile-20261209T181539-c5gh5y.zip",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.zip",
        "short.txt",
    ];

    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);

        for width in [70, 90, 110, 130] {
            for name in names {
                let lines = wrap_lines(&mut text, name, width, scale);
                let joined: String = lines.iter().map(|line| &name[line.clone()]).collect();
                assert_eq!(joined, name);

                for line in &lines {
                    let value = name[line.clone()].trim_end();
                    let whole = text
                        .label(value, CAPTION_STYLE, CAPTION_LINE, scale)
                        .expect("label")
                        .width();
                    let row = Rect::new(0, 0, width, CAPTION_LINE);
                    let fitted = text
                        .ellipsized(value, CAPTION_STYLE, row, scale)
                        .map(|label| label.width());
                    eprintln!("{units} w{width} {value:?} whole {whole} fitted {fitted:?}");
                    assert_eq!(
                        fitted,
                        Some(whole),
                        "{units} {width} {value:?} would be ellipsized"
                    );
                }
            }
        }
    }
}

#[test]
fn punctuation_and_combining_marks_survive_visible_breaks() {
    let mut text = Text::hermetic();
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../font/tests/fixtures/NotoSans.ttf"
    );
    assert_eq!(
        text.font_bytes(),
        std::fs::metadata(fixture).unwrap().len() as usize
    );
    let name = "report-a\u{301}bcdefghijklmnop.txt";
    let width = text
        .label("report-a", CAPTION_STYLE, CAPTION_LINE, 1)
        .unwrap()
        .width();
    let lines = wrap_lines(&mut text, name, width, Scale::ONE);
    assert_eq!(&name[lines[0].clone()], "report-");
    assert!(lines.len() > 1);
    assert!(
        !lines
            .iter()
            .any(|line| name[line.clone()].starts_with('\u{301}'))
    );
    let cut = text.ellipsize(name, CAPTION_STYLE, width);
    assert!(cut.ends_with('…'));
    assert!(text.measure(&cut, CAPTION_STYLE) <= width);
}
