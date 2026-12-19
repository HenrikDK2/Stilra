use super::*;

#[test]
fn an_archive_offers_properties_like_any_file() {
    let declaration = Declaration {
        kind: MenuKind::archive(0, None, false),
        removal: [MenuItem::Row("Move to trash"), MenuItem::Row("Delete")],
        hints: &super::super::hints::Hints::new(&[]),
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

/// A bundled font alone: measurement never depends on installed system fonts or on
/// background fallback discovery, which made widths vary between runs.
fn fixture_text() -> stilra_app::ui::Text {
    let font = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
    );
    stilra_app::ui::Text::new(font, font).without_fallback_discovery()
}

fn folder(shift: bool, sharing: Option<bool>) -> super::super::MenuData {
    super::super::MenuData {
        kind: MenuKind::Folder { sharing, shift },
        target: Some("/home/test/Projects".into()),
        choices: None,
        default_label: String::new(),
        editor_label: String::new(),
        paste: false,
        removal: MenuItem::file_removal(true),
        hints: super::super::hints::Hints::new(&[]),
        compress: Some(true),
        flash: false,
        layout: None,
        actions: Vec::new(),
    }
}

#[test]
fn default_folder_groups_keep_their_keys_and_context() {
    let mut menu = folder(false, Some(false));
    let rows = menu.declaration(false).rows();
    let labels: Vec<_> = (0..rows.len()).map(|i| rows.at(i).1.label).collect();
    assert_eq!(
        labels,
        [
            "Open",
            "Open in terminal",
            "Cut",
            "Copy",
            "Rename",
            "Compress",
            "Share on network",
            "Properties",
            "Move to Trash"
        ]
    );
    let starts: Vec<_> = (0..rows.len()).filter(|&i| rows.at(i).1.section).collect();
    assert_eq!(starts, [2, 5, 8]);
    assert_eq!(rows.at(2).1.shortcut, "Ctrl+X");
    assert_eq!(rows.at(3).1.shortcut, "Ctrl+C");
    assert_eq!(rows.at(7).1.shortcut, "Alt+Enter");
    menu.paste = true;
    let rows = menu.declaration(false).rows();
    assert_eq!(rows.at(4).1.label, "Paste into");
    assert_eq!(rows.at(4).1.shortcut, "Ctrl+V");
    let unavailable = folder(false, None);
    let rows = unavailable.declaration(false).rows();
    assert!((0..rows.len()).all(|i| rows.at(i).0 != Choice::Share));
}

#[test]
fn shift_and_trash_route_only_the_last_row_to_confirmed_delete() {
    use crate::app::{bindings::Action, menu::Command};
    use stilra_app::ui::{
        Rect,
        widgets::{Menu, MenuAction},
    };
    for (shift, trash) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut data = folder(shift, None);
        data.removal = MenuItem::file_removal(!trash);
        let rows = data.declaration(false).rows();
        let last = rows.len() - 1;
        let mut menu = Menu::popup().quiet_focus();
        let area = Rect::new(0, 0, 320, 160);
        let mut key = |key| menu.key_popup(area, key, rows.len(), |i| rows.at(i).1);
        assert_eq!(key(107), MenuAction::Redraw);
        let action = key(28);
        assert_eq!(action, MenuAction::Activate(last));
        let row = rows.at(last).1;
        assert!(row.enabled && row.destructive && row.section);
        let command = data.command(action, false);
        if shift || trash {
            assert_eq!(row.shortcut, "Shift+Delete");
            assert!(matches!(command, Some(Command::Operation(Action::Delete))));
        } else {
            assert_eq!(row.shortcut, "Delete");
            assert!(matches!(command, Some(Command::Operation(Action::Trash))));
        }
    }
}

#[test]
fn explicit_folder_menus_preserve_both_removals_and_sharing() {
    for shared in [false, true] {
        let mut menu = folder(true, Some(shared));
        let mut layout = super::super::Layout::default();
        let names = ["share", "delete", "trash", "paste"].map(String::from);
        assert!(layout.set("folder", &names));
        menu.layout = layout.resolve(menu.kind, &[]);
        let rows = menu.declaration(false).rows();
        assert_eq!(rows.len(), 4);
        assert_eq!(
            rows.at(0).1.label,
            if shared {
                "Manage sharing"
            } else {
                "Share on network"
            }
        );
        assert!(rows.at(1).0 == Choice::Delete && rows.at(2).0 == Choice::Trash);
        assert!(rows.at(3).0 == Choice::PasteInto && !rows.at(3).1.enabled);
    }
}

#[test]
fn item_menu_width_preserves_the_card_and_fits_the_window() {
    for kind in [
        folder(false, Some(false)).kind,
        MenuKind::context(0, true, None, false),
        MenuKind::archive(0, None, false),
    ] {
        assert_eq!(kind.popup_width(200, 280, 800), 280);
        assert_eq!(kind.popup_width(360, 280, 800), 360);
        assert_eq!(kind.popup_width(360, 280, 240), 240);
    }
    assert_eq!(MenuKind::Sort.popup_width(160, 0, 800), 160);
}

/// Widths, shadow included, of the menus before their rows lost "Delete permanently
/// Shift+Delete" and the label dots: logical pixels at 1x, the owner's 1.15x and 2x. The
/// background menu at 1x is 8 narrower since only digits take tabular figures.
#[test]
fn context_menu_widths_stay_where_they_were() {
    // Widths below are measured with the bundled fixture font (see `fixture_text`).
    use stilra_app::ui::{Scale, widgets::Menu};
    let mut text = fixture_text();
    let mut width = |kind: MenuKind, scale: Scale, listed: bool| {
        let mut menu = folder(false, Some(false));
        menu.kind = kind;
        menu.choices = listed.then(|| {
            std::sync::Arc::new(files_ops::apps::Choices {
                mime: String::new(),
                default: None,
                fallback: None,
                handlers: Vec::new(),
                all: Vec::new(),
                editors: Vec::new(),
            })
        });
        let rows = menu.declaration(false).rows();
        let (measured, _) =
            Menu::popup_size(&mut text, scale, rows.len(), |index| rows.at(index).1);
        let leading = (0..rows.len()).any(|index| rows.at(index).1.icon.is_some());
        let floor = kind.popup_floor(&mut text, scale, leading);
        kind.popup_width(measured, floor, 2000)
    };

    for (scale, items, background, applications, loading) in [
        (Scale::ONE, 280, 256, 184, 160),
        (Scale::from_units(138), 288, 256, 192, 168),
        (Scale::from_integer(2), 280, 248, 184, 160),
    ] {
        assert_eq!(width(folder(false, Some(false)).kind, scale, false), items);
        assert_eq!(width(folder(true, None).kind, scale, false), items);
        assert_eq!(
            width(MenuKind::context(0, false, None, false), scale, false),
            items
        );
        assert_eq!(
            width(MenuKind::archive(0, None, false), scale, false),
            items
        );
        assert_eq!(
            width(MenuKind::Empty { show_sort: true }, scale, false),
            background
        );
        assert_eq!(width(MenuKind::Applications, scale, true), applications);
        assert_eq!(width(MenuKind::Applications, scale, false), loading);
    }
}

#[test]
fn terminal_action_requires_a_runnable_file_with_a_worker_stamp() {
    use crate::app::menu::Command;
    use files_ops::fileops::Stamp;
    use stilra_app::ui::widgets::MenuAction;

    let stamp = Stamp::from(&std::fs::metadata(std::env::current_exe().unwrap()).unwrap());
    let mut menu = folder(false, None);
    menu.kind = MenuKind::context(3, true, Some(stamp), false);
    let rows = menu.declaration(false).rows();
    assert_eq!(rows.at(0).1.label, "Run");
    assert_eq!(rows.at(1).1.label, "Run in terminal");
    assert_eq!(rows.at(2).1.label, "Open With");
    let action = menu.command(MenuAction::Activate(1), false);
    assert!(
        matches!(action, Some(Command::RunInTerminal(ref path, original)) if Some(path) == menu.target.as_ref() && original == stamp)
    );

    let mut layout = super::super::Layout::default();
    let names = ["run-in-terminal", "open"].map(String::from);
    assert!(layout.set("file", &names));
    menu.layout = layout.resolve(menu.kind, &[]);
    let rows = menu.declaration(false).rows();
    assert!(rows.at(0).0 == Choice::RunInTerminal && rows.at(1).0 == Choice::Run);
    for kind in [
        MenuKind::context(3, true, None, false),
        MenuKind::context(3, false, Some(stamp), false),
        MenuKind::archive(3, Some(stamp), false),
    ] {
        menu.kind = kind;
        let rows = menu.declaration(false).rows();
        assert_eq!(rows.len(), 1);
        assert!(rows.at(0).0 != Choice::RunInTerminal);
    }
}

#[test]
fn files_and_archives_keep_one_removal_action_after_properties() {
    for shift in [false, true] {
        for kind in [
            MenuKind::context(3, false, None, shift),
            MenuKind::archive(3, None, shift),
        ] {
            let mut menu = folder(false, None);
            menu.kind = kind;
            let rows = menu.declaration(false).rows();
            let last = rows.len() - 1;
            assert!(rows.at(last - 1).0 == Choice::Properties);
            assert!(rows.at(last).0 == if shift { Choice::Delete } else { Choice::Trash });
            assert!(rows.at(last).1.section);
            assert!((0..last).all(|i| !matches!(rows.at(i).0, Choice::Trash | Choice::Delete)));
            if matches!(kind, MenuKind::Archive { .. }) {
                let expected = if shift {
                    Choice::ExtractTrash
                } else {
                    Choice::ExtractHere
                };
                assert!(rows.at(2).0 == expected);
                assert!(rows.at(2).1.section);
                assert_eq!(rows.at(2).1.is_shifted(), shift);
                assert!(rows.at(3).0 != Choice::ExtractTrash);
                assert_eq!(rows.at(last).1.is_shifted(), shift);
            }
        }
    }
}

#[test]
fn reloaded_keys_change_hints_and_measurement_without_changing_commands() {
    use crate::app::theme::Settings;
    use stilra_app::ui::{Scale, widgets::Menu};
    let mut menu = folder(true, None);
    let mut text = fixture_text();
    let mut width = |rows: &Rows<'_>| {
        Menu::popup_size(&mut text, Scale::ONE, rows.len(), |index| rows.at(index).1).0
    };
    let original = menu.declaration(false).rows();
    let before = width(&original);
    let last = original.len() - 1;
    assert_eq!(original.at(last).1.shortcut, "Shift+Delete");
    let settings = Settings::parse(
        "files {\n keys {\n Ctrl+C = none\n Shift+Delete = copy\n Shift+Delete = none\n Ctrl+Alt+Shift+Super+PageDown = delete\n }\n}\n",
    );
    menu.hints = super::super::hints::Hints::new(&settings.bindings);
    let rows = menu.declaration(false).rows();
    assert!(rows.at(3).0 == Choice::Copy);
    assert_eq!(rows.at(3).1.shortcut, "");
    assert!(rows.at(last).0 == Choice::Delete);
    assert_eq!(rows.at(last).1.shortcut, "Ctrl+Alt+Shift+Super+PageDown");
    assert!(width(&rows) > before);
    assert_eq!(menu.kind.popup_width(width(&rows), 280, 250), 250);
}

#[test]
fn holding_shift_swaps_the_removal_row_and_releasing_swaps_it_back() {
    let mut data = folder(false, None);
    let last = |data: &super::super::MenuData| {
        let rows = data.declaration(false).rows();
        (rows.at(rows.len() - 1).0 == Choice::Delete, rows.len())
    };
    let (delete, count) = last(&data);
    assert!(!delete);

    data.kind = data.kind.with_shift(true);
    assert_eq!(data.kind.shift(), Some(true));
    assert_eq!(
        last(&data),
        (true, count),
        "same row count, so the popup keeps its size"
    );

    data.kind = data.kind.with_shift(false);
    assert_eq!(last(&data), (false, count));
    assert_eq!(MenuKind::Sort.with_shift(true).shift(), None);
}

#[test]
fn holding_shift_swaps_archive_extract_in_place_and_keeps_custom_layout() {
    use stilra_app::ui::{Scale, widgets::Menu};

    let mut data = folder(false, None);
    data.kind = MenuKind::archive(0, None, false);
    let base = data.declaration(false).rows();
    assert!(base.at(2).0 == Choice::ExtractHere);
    assert!(base.at(2).1.section && !base.at(2).1.is_shifted());
    let count = base.len();

    data.kind = data.kind.with_shift(true);
    let shifted = data.declaration(false).rows();
    assert_eq!(shifted.len(), count);
    assert!(shifted.at(2).0 == Choice::ExtractTrash);
    assert!(shifted.at(2).1.section && shifted.at(2).1.destructive && shifted.at(2).1.is_shifted());
    assert_eq!(shifted.at(2).1.shortcut, "Shift");

    // Archive popup_floor reserves width for "Extract and Trash Archive" + "Shift".
    let mut text = fixture_text();
    let floor = MenuKind::archive(0, None, false).popup_floor(&mut text, Scale::ONE, true);
    let shifted_width =
        Menu::popup_size(&mut text, Scale::ONE, shifted.len(), |i| shifted.at(i).1).0;
    assert!(
        floor >= shifted_width,
        "floor {floor} < shifted {shifted_width}"
    );

    // In Trash (`can_trash == false`), Shift does not swap ExtractHere to ExtractTrash.
    data.removal = MenuItem::file_removal(false);
    let in_trash = data.declaration(false).rows();
    assert!(in_trash.at(2).0 == Choice::ExtractHere);
    assert!(!in_trash.at(2).1.is_shifted());

    // Custom layout keeps both ExtractHere and ExtractTrash and never marks them shifted.
    data.removal = MenuItem::file_removal(true);
    let mut layout = super::super::Layout::default();
    let names = ["extract-here", "extract-trash"].map(String::from);
    assert!(layout.set("file", &names));
    data.layout = layout.resolve(data.kind, &[]);
    let custom = data.declaration(false).rows();
    assert_eq!(custom.len(), 2);
    assert!(custom.at(0).0 == Choice::ExtractHere && custom.at(1).0 == Choice::ExtractTrash);
    assert!(!custom.at(1).1.is_shifted());
}
