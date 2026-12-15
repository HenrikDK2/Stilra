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
    let before = members(2, "ANNS-PC", "NetBIOS");
    let after = members(2, "Ann (office)", "Nickname");
    let mut selected = TextEdit::new("ANNS-PC".into(), 0);
    selected.select_all();
    let mut typed = TextEdit::new("Ann (office)".into(), 0);
    typed.end();
    render(
        out,
        "02-rename-flow",
        "2  Rename in place: Enter or clicking away saves, Esc reverts",
        &[
            Panel {
                caption: "F2 or the row menu: the name is selected\nin place. Nothing else changes.",
                page: Page {
                    editing: Some((2, &selected, "ANNS-PC")),
                    ..page(&before)
                },
                menu: None,
            },
            Panel {
                caption: "Typing replaces it. Hidden characters are\ndropped and the length stops at 48.",
                page: Page {
                    editing: Some((2, &typed, "ANNS-PC")),
                    ..page(&before)
                },
                menu: None,
            },
            Panel {
                caption: "Enter or clicking away: saved at once.\nEsc would have restored ANNS-PC.",
                page: Page {
                    focus: Some(2),
                    ..page(&after)
                },
                menu: None,
            },
        ],
    );
}

fn invalid(out: &Path) {
    let before = members(2, "Ann (office)", "Nickname");
    let cleared = TextEdit::new(String::new(), 0);
    let capped: String = "Ann’s office laptop, second floor, back room, desk 4"
        .chars()
        .take(48)
        .collect();
    let mut full = TextEdit::new(capped, 0);
    full.end();
    render(
        out,
        "03-clear-and-guards",
        "3  Clearing restores the discovered name; typing guards leave nothing to report",
        &[
            Panel {
                caption: "Cleared: the discovered name shows dimmed\nin the field. Enter restores it and its source.",
                page: Page {
                    editing: Some((2, &cleared, "ANNS-PC")),
                    ..page(&before)
                },
                menu: None,
            },
            Panel {
                caption: "At 48 characters further typing is ignored,\nso a finished name is valid. No error text.",
                page: Page {
                    editing: Some((2, &full, "ANNS-PC")),
                    ..page(&before)
                },
                menu: None,
            },
            Panel {
                caption: "Esc, or a save that fails: the row keeps its\nprevious name; a failure is a desktop notification.",
                page: Page {
                    hover: Some(2),
                    ..page(&before)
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
