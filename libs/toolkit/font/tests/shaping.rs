use stilra_font::{Face, Font, Layout};

const FONT: &[u8] = include_bytes!("fixtures/NotoSans.ttf");

/// Largest accepted difference in pixels between shaped widths and the
/// widths the previous in-house shaper produced for the same strings.
const TOLERANCE: f32 = 1. / 64.;

fn layout(font: &Font, px: f32, weight: u16, tabular: bool) -> Layout<'_> {
    Layout::new(vec![Face::new(font, px, weight, tabular).unwrap()]).unwrap()
}

/// Line widths of the in-house kerning and tabular-digit shaper at the sizes,
/// weights and feature sets the UI draws, recorded before it was replaced.
#[test]
fn widths_match_the_previous_shaper() {
    let font = Font::parse(FONT).unwrap();
    let golden = [
        (14., 400, false, "AVATAR To Ty Yo WAVE", 145.852),
        (
            14.,
            400,
            false,
            "Files  Downloads/ report-final (2).pdf",
            238.742,
        ),
        (14., 400, false, "1,234.56 0123456789 1111 8888", 210.616),
        (
            14.,
            400,
            false,
            "Wi-Fi 100% — “quoted” it’s … naïve",
            236.768,
        ),
        (14., 400, false, "Привет мир Ελληνικά", 150.08),
        (14., 400, true, "1,234.56 0123456789 1111 8888", 210.616),
        (14., 700, true, "AVATAR To Ty Yo WAVE", 154.402),
        (
            14.,
            700,
            true,
            "Files  Downloads/ report-final (2).pdf",
            253.2983,
        ),
        (14., 700, true, "1,234.56 0123456789 1111 8888", 211.0336),
        (
            14.,
            700,
            true,
            "Wi-Fi 100% — “quoted” it’s … naïve",
            246.8548,
        ),
        (14., 700, true, "Привет мир Ελληνικά", 147.4667),
        (24., 500, true, "AVATAR To Ty Yo WAVE", 254.3566),
        (
            24.,
            500,
            true,
            "Files  Downloads/ report-final (2).pdf",
            416.6346,
        ),
        (24., 500, true, "1,234.56 0123456789 1111 8888", 361.267),
        (
            24.,
            500,
            true,
            "Wi-Fi 100% — “quoted” it’s … naïve",
            410.9898,
        ),
        (24., 500, true, "Привет мир Ελληνικά", 255.9582),
    ];

    for (px, weight, tabular, text, expected) in golden {
        let width = layout(&font, px, weight, tabular).measure(text);
        assert!(
            (width - expected).abs() <= TOLERANCE,
            "{text:?} at {px}px weight {weight}: {width} vs {expected}"
        );
    }
}

#[test]
fn kerning_tightens_pairs_and_keeps_one_glyph_per_character() {
    let font = Font::parse(FONT).unwrap();
    let layout = layout(&font, 40., 400, false);

    let pair = layout.measure("AV");
    assert!(pair < layout.measure("A") + layout.measure("V") - 1.);

    let line = layout.line("AVATAR To");
    assert_eq!(line.glyphs.len(), 9);
    assert!(line.glyphs.windows(2).all(|pair| pair[0].x < pair[1].x));
    assert!((line.width - layout.measure("AVATAR To")).abs() < 1e-4);
}

#[test]
fn weight_changes_widths_of_the_variable_font() {
    let font = Font::parse(FONT).unwrap();
    let regular = layout(&font, 16., 400, false).measure("Downloads");
    let bold = layout(&font, 16., 700, false).measure("Downloads");

    assert!(bold > regular + 1.);
}

#[test]
fn ligatures_and_default_ignorables_keep_a_glyph_per_character() {
    let font = Font::parse(FONT).unwrap();
    let layout = layout(&font, 20., 400, false);

    for text in [
        "office fi fl ffi",
        "x\u{ad}y",
        "a\u{200b}b",
        "e\u{301}x",
        "ABC日本語DEF",
    ] {
        assert_eq!(
            layout.line(text).glyphs.len(),
            text.chars().count(),
            "{text:?}"
        );
    }

    // Soft hyphens and zero width spaces take no room.
    let plain = layout.measure("xy");
    assert!((layout.measure("x\u{ad}y") - plain).abs() < 1e-3);
    assert!((layout.measure("x\u{200b}y") - plain).abs() < 1e-3);
}

#[test]
fn ellipsis_keeps_the_prefix_within_the_width() {
    let font = Font::parse(FONT).unwrap();
    let layout = layout(&font, 14., 400, false);
    let text = "AVATAR Tower Yoyo — a long file name.tar.gz";

    for width in [20., 55.5, 80., 133., 200.] {
        let shortened = layout.ellipsize(text, width);
        assert!(
            layout.measure(&shortened) <= width + 1e-3,
            "{width}: {shortened:?}"
        );
        assert!(shortened.ends_with('…') || shortened == text);
    }
}

#[test]
fn invisible_breaks_stay_hidden_after_accent_composition_changes_the_glyph_count() {
    let font = Font::parse(FONT).unwrap();
    let layout = layout(&font, 20., 400, false);
    for prefix in ["Cafe\u{301}", "Café"] {
        let plain = layout.line(&format!("{prefix}menu"));
        let index = prefix.chars().count();

        for marker in ['\u{ad}', '\u{200b}'] {
            let text = format!("{prefix}{marker}menu");
            let line = layout.line(&text);
            assert_eq!(line.glyphs.len(), text.chars().count());
            assert_eq!(line.width, plain.width);
            assert_eq!(line.glyphs[index].advance, 0.);
            assert_eq!(line.glyphs[index + 1].x, plain.glyphs[index].x);
        }
    }
}

/// The plan and buffer cache never changes what is shaped: glyphs, pen positions and
/// advances match bit for bit with the cache off, on its first use and on reuse.
#[test]
fn shape_plan_cache_keeps_glyph_output() {
    let font = Font::parse(FONT).unwrap();
    let texts = [
        "AVATAR To Ty Yo WAVE",
        "Files  Downloads/ report-final (2).pdf",
        "1,234.56 0123456789 1111 8888",
        "12:34 5:06 7",
        "Привет мир Ελληνικά",
        "fi fl ffi ae\u{ad}ro\u{200b}x",
    ];

    for (px, weight, tabular) in [(14., 400, false), (14., 700, true), (24., 500, true)] {
        let layout = layout(&font, px, weight, tabular);
        let shape =
            |on, text| stilra_sys::opt::with_opt("font-shape-plan-cache", on, || layout.line(text));

        for text in texts {
            let old = shape(false, text);
            for _ in 0..2 {
                let new = shape(true, text);
                assert_eq!(old.width.to_bits(), new.width.to_bits(), "{text}");
                assert_eq!(old.glyphs.len(), new.glyphs.len(), "{text}");
                for (old, new) in old.glyphs.iter().zip(&new.glyphs) {
                    assert_eq!((old.face, old.id), (new.face, new.id), "{text}");
                    assert_eq!(old.x.to_bits(), new.x.to_bits(), "{text}");
                    assert_eq!(old.advance.to_bits(), new.advance.to_bits(), "{text}");
                }
            }
        }
    }
}

#[test]
fn mixed_filenames_keep_logical_slots_digits_and_a_fitting_prefix() {
    // This subset lacks both scripts. Exercise fallback slots without assuming
    // that a missing glyph proves anything about native script shaping.
    let font = Font::parse(FONT).unwrap();
    let layout = layout(&font, 20., 400, false);
    let prefix = "B…";
    let limit = layout.measure(prefix) + 0.01;
    for name in ["Bשלום-12.txt", "Bسلام-12.txt", "Bس12ת34.pdf"] {
        let line = layout.line(name);
        assert_eq!(line.glyphs.len(), name.chars().count());
        for (glyph, letter) in line.glyphs.iter().zip(name.chars()) {
            assert_eq!(glyph.id, font.glyph(letter).unwrap_or(0), "{name}");
        }

        let digits = name.find("12").unwrap();
        let start = name[..digits].chars().count();
        let left = layout.measure(&name[..digits]);
        let right = layout.measure(&name[..digits + 2]);
        assert!((line.glyphs[start].x - left).abs() < TOLERANCE);
        assert!((line.glyphs[start + 2].x - right).abs() < TOLERANCE);
        assert!(right > left);
        assert_eq!(layout.ellipsize(name, limit), prefix);
        assert_eq!(layout.wrap(name, limit, 1), [prefix]);
    }
}
