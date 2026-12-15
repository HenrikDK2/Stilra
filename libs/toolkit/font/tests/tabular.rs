use stilra_font::{Face, Font, Layout};

/// Inter Variable reduced to the glyphs below; its `tnum` feature also widens
/// the hyphen, `+`, `=`, `:` and the punctuation of numbers.
const FONT: &[u8] = include_bytes!("fixtures/InterSubset.ttf");

/// Design units per em in Inter.
const UNITS: f32 = 2048.;
const HYPHEN: f32 = 942.;
const TABULAR_DIGIT: f32 = 1328.;

fn layout(font: &Font, tabular: bool) -> Layout<'_> {
    Layout::new(vec![Face::new(font, 1024., 400, tabular).unwrap()]).unwrap()
}

fn em(advance: f32) -> f32 {
    advance * UNITS / 1024.
}

#[test]
fn hyphens_keep_the_fonts_advance_in_tabular_text() {
    let font = Font::parse(FONT).unwrap();
    let layout = layout(&font, true);

    for text in ["Café-WiFi", "ANNS-PC", "sign-in", "A-B"] {
        let line = layout.line(text);
        let at = text.find('-').unwrap();
        let glyph = line.glyphs[text[..at].chars().count()];

        assert!(
            (em(glyph.advance) - HYPHEN).abs() < 1.,
            "{text:?}: hyphen advance {} design units, font says {HYPHEN}",
            em(glyph.advance)
        );
    }
}

#[test]
fn tabular_figures_leave_text_without_digits_untouched() {
    let font = Font::parse(FONT).unwrap();
    let (plain, tabular) = (layout(&font, false), layout(&font, true));

    for text in [
        "Café-WiFi · ANNA-LAPTOP · sign-in",
        "a+b=c: d, e. f/g",
        "ANNS-PC",
    ] {
        let (plain, tabular) = (plain.line(text), tabular.line(text));

        assert_eq!(plain.width, tabular.width, "{text:?}");
        for (a, b) in plain.glyphs.iter().zip(&tabular.glyphs) {
            assert_eq!((a.id, a.x, a.advance), (b.id, b.x, b.advance), "{text:?}");
        }
    }
}

#[test]
fn tabular_figures_reach_digits_only() {
    let font = Font::parse(FONT).unwrap();
    let (plain, tabular) = (layout(&font, false), layout(&font, true));
    let text = "sign-in 10.147.17.5 +1 - 2:30";
    let (before, after) = (plain.line(text), tabular.line(text));

    for (ch, (a, b)) in text.chars().zip(before.glyphs.iter().zip(&after.glyphs)) {
        if ch.is_ascii_digit() {
            assert!(
                (em(b.advance) - TABULAR_DIGIT).abs() < 1.,
                "{ch}: {}",
                em(b.advance)
            );
        } else {
            assert_eq!(a.advance, b.advance, "{ch:?}");
        }
    }
}
