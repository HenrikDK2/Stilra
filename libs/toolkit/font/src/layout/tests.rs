use super::*;

#[test]
fn narrow_wrap_shapes_only_visible_prefixes_with_kerning() {
    let font =
        crate::Font::parse(include_bytes!("../../tests/fixtures/NotoSans.ttf").as_slice()).unwrap();
    let layout = Layout::new(vec![Face::new(&font, 20., 400, false).unwrap()]).unwrap();
    let text = "AV To ".repeat(1000);
    let width = layout.measure("AV ") + 0.01;
    for max in [1, 3, 200] {
        SHAPED.set(0);
        let lines = layout.wrap(&text, width, max);
        let chars = SHAPED.get();
        assert!(
            chars <= max * 24 + 16,
            "{max} lines shaped {chars} characters"
        );
        assert_eq!(lines.len(), max);
        assert!(lines.last().unwrap().ends_with('…'));
        for (i, line) in lines.iter().take(max - 1).enumerate() {
            assert_eq!(line, if i % 2 == 0 { "AV" } else { "To" });
        }
    }

    for text in [
        "AVAVAVAVAVAVAVAVAVAVAVAV",
        "A long word then a space",
        "abc 👩‍💻 def ghi jklmnop",
    ] {
        for w in [1., 35., 130., 190.] {
            let full = layout.line(text);
            let prefix = layout.wrap_prefix(text, w);
            if full.width > w {
                assert_eq!(break_index(text, full, w), break_index(text, prefix, w));
            }
        }
    }
}
