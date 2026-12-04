use shared_font::{Face, Font, FontIndex, GlyphCache, Layout};
use shared_test::Sandbox;
use std::path::PathBuf;

const FIXTURE: &[u8] = include_bytes!("fixtures/NotoSans.ttf");

#[test]
fn panel_text() {
    let font = Font::parse(FIXTURE).unwrap();
    assert_eq!(font.units_per_em(), 1000);
    assert!(font.glyph('界').is_none());
    assert!(font.glyph('\u{1df1e}').is_some());
    let glyph = font.glyph('é').unwrap();
    let mut cache = GlyphCache::new(1);
    let mut masses = Vec::new();

    for (weight, advance_units) in [(300, 608.), (400, 639.), (600, 672.), (650, 682.)] {
        let metrics = Layout::new(vec![Face::new(&font, 13., weight, false).unwrap()]).unwrap();
        assert!((metrics.measure("A") * 1000. / 13. - advance_units).abs() <= 0.51);
        let face = Face::new(&font, 13., weight, true).unwrap();
        let mask = &cache.get(&face, glyph, 1, false).unwrap().mask;
        assert!(mask.width > 3 && mask.height >= 9);
        assert!(mask.pixels.iter().any(|&v| v > 0 && v < 255));
        masses.push(mask.pixels.iter().map(|&v| v as u32).sum::<u32>());
    }

    assert!(
        masses.windows(2).all(|pair| pair[0] < pair[1]),
        "{masses:?}"
    );
    let layout = Layout::new(vec![Face::new(&font, 13., 400, true).unwrap()]).unwrap();
    let pair = layout.line("AV");
    assert!(pair.width < layout.measure("A") + layout.measure("V"));
    assert_eq!(pair.glyphs[1].x + pair.glyphs[1].advance, pair.width);
    assert_eq!(layout.measure("111"), layout.measure("888"));
    let width = layout.measure("abc…");
    assert_eq!(layout.ellipsize("abcdefghi", width), "abc…");
    let wrapped = layout.wrap("abc def ghi jkl", width, 2);
    assert_eq!(wrapped.len(), 2);
    assert!(wrapped.last().unwrap().ends_with('…'));
    assert!(wrapped.iter().all(|line| layout.measure(line) <= width));
}

#[test]
fn discovery_from_names_and_paths() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let sandbox = Sandbox::new("wm-font-index");
    let cache = sandbox.join("index");

    for _ in 0..2 {
        let index = FontIndex::scan(std::slice::from_ref(&root), Some(&cache));
        assert!(index.load("Noto Sans", "Regular").is_some());
        assert!(
            index
                .load(root.join("NotoSans.ttf").to_str().unwrap(), "Regular")
                .is_some()
        );
    }

    assert!(cache.is_file(), "scan wrote the index cache");
}

#[test]
fn fallback_across_unicode_maps() {
    // Limit the primary face to the fixture's BMP cmap. The fallback retains
    // the same outlines and full Unicode coverage, including U+1DF1E.
    let mut bmp = FIXTURE.to_vec();
    let cmap_record = bmp[12..]
        .as_chunks::<16>()
        .0
        .iter()
        .find(|r| &r[..4] == b"cmap")
        .unwrap();
    let offset = u32::from_be_bytes(cmap_record[8..12].try_into().unwrap()) as usize;
    let cmap = &mut bmp[offset..];
    let count = u16::from_be_bytes([cmap[2], cmap[3]]) as usize;

    for index in 0..count {
        let record = 4 + 8 * index;
        let subtable =
            u32::from_be_bytes(cmap[record + 4..record + 8].try_into().unwrap()) as usize;

        if cmap[subtable..subtable + 2] == 12u16.to_be_bytes() {
            cmap[record..record + 2].copy_from_slice(&0xffffu16.to_be_bytes());
        }
    }

    let primary = Font::parse(bmp).unwrap();
    let fallback = Font::parse(FIXTURE).unwrap();
    let layout = Layout::new(vec![
        Face::new(&primary, 13., 400, false).unwrap(),
        Face::new(&fallback, 13., 400, false).unwrap(),
    ])
    .unwrap();
    let line = layout.line("A\u{1df1e}V");
    assert_eq!(
        line.glyphs.iter().map(|g| g.face).collect::<Vec<_>>(),
        [0, 1, 0]
    );
}
