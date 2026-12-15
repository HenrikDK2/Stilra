//! The four mockup sheets.
use super::*;

pub fn all() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output directory"));
    rows(&out);
    rename(&out);
    invalid(&out);
    menu(&out);
}

fn rows(out: &Path) {
    // 1. Names with their source, presence and latency-free rows.
    let list = MEMBERS;
    render(
        out,
        "01-member-rows",
        "1  Member list: each name shows its source; the dot shows whether the device answers",
        &[Panel {
            caption: "Dot: answers · does not answer · unknown (ring).\nNickname, then directory, then the device’s own name, then its ID.",
            page: Page {
                hover: Some(1),
                ..page(&list)
            },
            menu: None,
        }],
    );
}

fn rename(out: &Path) {
    // 2. Rename flow: focus, editing, saved.
    let before = members(2, "ANNS-PC", "NetBIOS");
    let after = members(2, "Ann (office)", "Nickname");
    let anns = TextEdit::new("ANNS-PC".into(), 0);
    let mut selected = anns;
    selected.select_all();
    let mut typed = TextEdit::new("Ann (office)".into(), 0);
    typed.end();
    render(
        out,
        "02-rename-flow",
        "2  Rename inline: F2 or the row menu; Enter saves; the row keeps its place",
        &[
            Panel {
                caption: "Keyboard focus on a row: F2 renames.\nNo dialog.",
                page: Page {
                    focus: Some(2),
                    footer: Footer::Hint("or right-click for Rename"),
                    ..page(&before)
                },
                menu: None,
            },
            Panel {
                caption: "Editing: the current name is selected;\ntype to replace it.",
                page: Page {
                    editing: Some((2, &selected, false)),
                    footer: Footer::Editing("Empty restores ANNS-PC"),
                    ..page(&before)
                },
                menu: None,
            },
            Panel {
                caption: "Saved: shown at once, kept on this\ncomputer only, never sent anywhere.",
                page: Page {
                    focus: Some(2),
                    editing: None,
                    footer: Footer::None,
                    ..page(&after)
                },
                menu: None,
            },
        ],
    );
    let _ = &typed;
}

fn invalid(out: &Path) {
    let after = members(2, "Ann (office)", "Nickname");
    // 3. Empty and invalid names.
    let cleared = TextEdit::new(String::new(), 0);
    let mut bad = TextEdit::new("Ann\u{2060}\u{2060}".into(), 0);
    bad.end();
    render(
        out,
        "03-empty-and-invalid",
        "3  Empty restores the discovered name; an invalid name stays open with the reason",
        &[
            Panel {
                caption: "Empty, then Enter: clears the nickname;\nthe row returns to the device’s own name.",
                page: Page {
                    editing: Some((2, &cleared, false)),
                    footer: Footer::Editing("Empty restores ANNS-PC"),
                    ..page(&after)
                },
                menu: None,
            },
            Panel {
                caption: "Invalid (hidden characters, over 48):\nnothing is saved; the field stays open.",
                page: Page {
                    editing: Some((2, &bad, true)),
                    footer: Footer::Error("Names can’t contain hidden characters or exceed 48."),
                    ..page(&after)
                },
                menu: None,
            },
        ],
    );
}

fn menu(out: &Path) {
    let after = members(2, "Ann (office)", "Nickname");
    // 4. Context menu with Rename and Reset name.
    let reset = members(2, "ANNS-PC", "NetBIOS");
    render(
        out,
        "04-menu-and-reset-name",
        "4  Right-click a member: Rename, Reset name (only with a nickname), Copy virtual IP",
        &[
            Panel {
                caption: "Menu on a nicknamed row:\nReset name is available.",
                page: Page {
                    hover: Some(2),
                    ..page(&after)
                },
                menu: Some(MenuAt {
                    row: 2,
                    hover: 1,
                    reset: true,
                }),
            },
            Panel {
                caption: "After Reset name: the discovered name\nand its source return.",
                page: Page {
                    hover: Some(2),
                    ..page(&reset)
                },
                menu: None,
            },
            Panel {
                caption: "Menu on a row without a nickname:\nReset name is dimmed.",
                page: Page {
                    hover: Some(2),
                    ..page(&reset)
                },
                menu: Some(MenuAt {
                    row: 2,
                    hover: 0,
                    reset: false,
                }),
            },
        ],
    );
}
