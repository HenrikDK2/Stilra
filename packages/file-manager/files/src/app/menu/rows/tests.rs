use super::*;

#[test]
fn an_archive_offers_properties_like_any_file() {
    let declaration = Declaration {
        kind: MenuKind::archive(0, true),
        removal: [MenuItem::Row("Move to trash"), MenuItem::Row("Delete")],
        compress: Some(true),
        flash: true,
        layout: None,
        actions: &[],
        choices: None,
        default_label: "Open",
        editor_label: "Open in editor",
        paste: false,
        hidden: false,
    };

    let (items, count) = declaration.items();

    assert!(
        items[..count]
            .iter()
            .any(|(choice, _)| *choice == Choice::Properties)
    );
}
