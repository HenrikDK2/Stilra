use super::*;

#[test]
fn text_caches_share_a_font_set_by_path() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../font/tests/fixtures/NotoSans.ttf"
    );
    let size = std::fs::metadata(path).unwrap().len() as usize;
    let families = [Family::new(path, false), Family::new(path, false)];
    let fonts = || families.iter().flat_map(|family| &family.fonts);

    assert_eq!(fonts().count(), 2);
    assert_eq!(Font::retained_bytes(fonts()), size, "one copy for both");
}
