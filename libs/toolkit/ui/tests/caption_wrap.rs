//! Every wrapped caption line draws whole inside the width it was wrapped for.

use stilra_font::FontIndex;
use stilra_scale::Scale;
use stilra_ui::widgets::{CAPTION_LINE, CAPTION_STYLE, wrap_lines};
use stilra_ui::{Rect, Text};

#[test]
fn wrapped_lines_draw_without_ellipsis_inside_their_width() {
    let index = FontIndex::discover();
    let Some(path) = ["Inter", "Noto Sans", "DejaVu Sans", "FreeSans"]
        .into_iter()
        .find_map(|family| {
            index
                .resolve(family, "Medium")
                .or_else(|| index.resolve(family, "Regular"))
        })
    else {
        eprintln!("no system font");
        return;
    };
    let path = path.to_string_lossy().into_owned();
    let mut text = Text::new(&path, &path);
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
