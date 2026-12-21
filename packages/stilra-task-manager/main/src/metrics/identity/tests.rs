use super::*;
use std::os::unix::fs::symlink;
use stilra_test::Sandbox;

fn install(path: &Path, id: &str, name: &str, command: &str) {
    fs::write(
        path.join(format!("{id}.desktop")),
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec={command}\nIcon={id}-art\n"),
    )
    .unwrap();
}

#[test]
fn launcher_metadata_survives_wrapping_and_linux_truncation() {
    let root = Sandbox::new("task-id");
    let path = root.path();
    install(
        path,
        "org.mozilla.Firefox",
        "Firefox",
        "/nix/store/firefox %u",
    );
    install(
        path,
        "org.mozilla.Thunderbird",
        "Thunderbird",
        "thunderbird",
    );
    install(path, "com.chat.Discord", "Discord", "discord");
    install(path, "files", "Files", "stilra-files %f");
    install(
        path,
        "stilra-task-manager",
        "Task Manager",
        "stilra-task-manager",
    );
    install(
        path,
        "org.other.Mail",
        "Mail",
        "env WINDOW=2 mailer\nStartupWMClass=m-api",
    );
    let catalog = Catalog::scan(&Applications::scan(&[path.into()]));
    for (comm, name, id) in [
        (".firefox-wrappe", "Firefox", "org.mozilla.Firefox"),
        (".thunderbird-wr", "Thunderbird", "org.mozilla.Thunderbird"),
        (".Discord-wrappe", "Discord", "com.chat.Discord"),
        (".stilra-files-w", "Files", "files"),
        ("stilra-task-man", "Task Manager", "stilra-task-manager"),
        ("m-api", "Mail", "org.other.Mail"),
    ] {
        let identity = catalog.resolve(path, comm).unwrap();
        assert_eq!(identity.name, name);
        assert_eq!(identity.desktop_id.as_deref(), Some(id));
        assert_eq!(catalog.icons[id], format!("{id}-art"));
        assert!(Arc::ptr_eq(
            &identity,
            &catalog.resolve(path, comm).unwrap()
        ));
    }
    for unrelated in ["fire", "firefoxx", ".firefox-wrap", "env", "thunderbird-x"] {
        assert!(catalog.resolve(path, unrelated).is_none());
    }
}

#[test]
fn collisions_need_the_full_executable_and_cannot_relabel_interpreters() {
    let root = Sandbox::new("task-collision");
    let path = root.path();
    install(path, "one", "Editor", "long-editor-binary");
    install(path, "two", "Explorer", "long-editor-browser");
    install(path, "three", "Script", "python3 /tmp/example");
    let catalog = Catalog::scan(&Applications::scan(&[path.into()]));
    assert!(catalog.resolve(path, "python3").is_none());
    assert!(catalog.resolve(path, "long-editor-bin").is_some());
    assert!(catalog.resolve(path, ".long-editor-br").is_some());
    let prefix = "long-editor-b";
    let other = Sandbox::new("task-same");
    let path = other.path();
    install(path, "one", "Editor", &format!("{prefix}in-one"));
    install(path, "two", "Explorer", &format!("{prefix}in-two"));
    let catalog = Catalog::scan(&Applications::scan(&[path.into()]));
    assert!(catalog.resolve(path, "long-editor-bin").is_none());
    symlink("/nix/store/long-editor-bin-two", path.join("exe")).unwrap();
    assert_eq!(
        catalog.resolve(path, "long-editor-bin").unwrap().name,
        "Explorer"
    );
}

#[test]
fn background_wrappers_require_a_matching_basename() {
    for (comm, binary) in [
        (".stilra-notify-", "stilra-notify"),
        (".stilra-session", "stilra-session"),
    ] {
        let root = Sandbox::new("task-wrapper");
        let path = root.path();
        let catalog = Catalog::default();
        assert!(catalog.resolve(path, comm).is_none());
        symlink(
            format!("/nix/store/example/bin/.{binary}-wrapped"),
            path.join("exe"),
        )
        .unwrap();
        assert_eq!(catalog.resolve(path, comm).unwrap().name, binary);
        assert!(catalog.resolve(path, ".something-else").is_none());
    }
}

#[test]
fn polkit_role_never_copies_other_arguments_or_incomplete_flags() {
    let root = Sandbox::new("task-role");
    let path = root.path();
    let catalog = Catalog::default();
    assert!(catalog.resolve(path, "stilra-polkit").is_none());
    for (args, expected) in [
        ("--watch-parent\0", None),
        ("--network=secret\0--keyring", None),
        (
            "--watch-parent\0--network\0secret\0",
            Some("stilra-polkit --network"),
        ),
        ("--network\0--keyring\0", Some("stilra-polkit --keyring")),
    ] {
        fs::write(path.join("cmdline"), format!("/bin/stilra-polkit\0{args}")).unwrap();
        let role = catalog.resolve(path, "stilra-polkit");
        assert_eq!(role.as_ref().map(|r| r.name.as_str()), expected);
        assert!(catalog.resolve(path, "other").is_none());
    }
    fs::write(path.join("cmdline"), b"other\0--network\0").unwrap();
    assert!(catalog.resolve(path, "stilra-polkit").is_none());
    fs::write(
        path.join("cmdline"),
        format!("stilra-polkit\0{}\0--keyring\0", "x".repeat(4096)),
    )
    .unwrap();
    assert!(catalog.resolve(path, "stilra-polkit").is_none());
}

#[test]
fn same_launcher_through_a_helper_groups_without_absorbing_another_application() {
    use crate::{Scope, table::Kind};
    let root = Sandbox::new("application-launchers");
    let path = root.path();
    install(path, "org.example.Browser", "Browser", "browser");
    install(path, "org.example.Mail", "Mail", "mail");
    let catalog = Catalog::scan(&Applications::scan(&[path.into()]));
    let mut app = crate::tests::fixture();
    let mut snapshot = app.snapshot.clone();
    snapshot.processes.truncate(5);
    for (row, (name, parent)) in snapshot.processes.iter_mut().zip([
        ("browser", 1),
        ("helper", 2_000_000),
        ("browser", 2_000_001),
        ("mail", 2_000_001),
        ("browser", 1),
    ]) {
        row.identity = catalog.resolve(path, name);
        row.parent_pid = parent;
        if row.identity.is_none() {
            row.scope = Scope::Background;
        }
    }
    app.filter = 1;
    app.received(snapshot);
    assert_eq!(app.visible.len(), 3);
    assert!(matches!(&app.visible[0].kind,Kind::Group(summary) if summary.count == 3));
    app.toggle_group(0);
    app.select_all();
    let pids: Vec<_> = app.targets().map(|task| task.key.pid).collect();
    assert_eq!(
        pids,
        [2_000_000, 2_000_001, 2_000_002, 2_000_003, 2_000_004]
    );
    assert!(matches!(app.visible[4].kind, Kind::Single));
    assert!(matches!(app.visible[5].kind, Kind::Single));
}

#[test]
fn steam_shortcuts_preserve_the_client_and_its_process_tree() {
    use crate::{Scope, table::Kind};
    for id in ["steam", "com.valvesoftware.Steam", "client"] {
        let root = Sandbox::new("steam-launchers");
        let path = root.path();
        let launch = if id == "client" {
            "env FOO=1 steam %U\nStartupWMClass=Steam"
        } else {
            "/nix/store/example-steam/bin/steam %U"
        };
        install(path, id, "Steam", launch);
        install(path, "game", "Game", "steam steam://rungameid/123");
        install(path, "other", "Other", "steam -applaunch 456");
        let catalog = Catalog::scan(&Applications::scan(&[path.into()]));
        let mut app = crate::tests::fixture();
        let mut snapshot = app.snapshot.clone();
        snapshot.processes.truncate(5);
        for (row, (name, parent)) in snapshot.processes.iter_mut().zip([
            ("steam", 1),
            ("steamwebhelper", 2_000_000),
            ("steamwebhelper", 2_000_001),
            ("game", 2_000_000),
            ("steamwebhelper", 1),
        ]) {
            row.name = name.into();
            row.identity = catalog.resolve(path, name);
            row.parent_pid = parent;
            if row.identity.is_none() {
                row.scope = Scope::Background;
            }
        }
        app.filter = 1;
        app.received(snapshot);
        assert_eq!(app.visible.len(), 2, "{id}");
        let Kind::Group(summary) = &app.visible[0].kind else {
            panic!()
        };
        assert_eq!(summary.totals.desktop_id(), Some(id));
        assert_eq!(summary.totals.display_name(), "Steam");
        assert_eq!(summary.count, 3);
        assert_eq!(summary.totals.cpu, Some(57.));
        assert_eq!(summary.totals.memory, 3 * 4096);
        assert_eq!(app.row(1).desktop_id(), Some("game"));
        assert_eq!(
            catalog.resolve(path, ".steam-wrapped").unwrap().name,
            "Steam"
        );
        app.filter = 0;
        app.rebuild(true);
        assert_eq!(app.visible.len(), 5);
        assert!(
            app.visible
                .iter()
                .all(|row| matches!(row.kind, Kind::Single))
        );
    }
}

#[test]
fn competing_launcher_ids_stay_ambiguous_even_with_a_shared_executable() {
    let root = Sandbox::new("ambiguous-launchers");
    let path = root.path();
    install(path, "one.Editor", "First", "editor");
    install(path, "two.Editor", "Second", "editor");
    install(path, "shortcut", "Shortcut", "editor file");
    let catalog = Catalog::scan(&Applications::scan(&[path.into()]));
    assert!(catalog.resolve(path, "editor").is_none());
}

#[test]
fn exact_client_id_wins_over_suffix_and_window_class() {
    let root = Sandbox::new("steam-clients");
    let path = root.path();
    install(path, "steam", "Steam", "steam %U");
    install(
        path,
        "com.valvesoftware.Steam",
        "Flatpak",
        "flatpak run com.valvesoftware.Steam",
    );
    install(
        path,
        "game",
        "Game",
        "steam -applaunch 42\nStartupWMClass=Steam",
    );
    let catalog = Catalog::scan(&Applications::scan(&[path.into()]));
    assert_eq!(catalog.resolve(path, "steam").unwrap().name, "Steam");
}

#[test]
fn lowercase_matches_std_for_short_and_long_names() {
    for name in [
        "",
        "Steam",
        "ABCDEFGHIJKLMNO",
        "ABCDEFGHIJKLMNOP",
        "Ünï-Code",
        ".X-wrapped",
    ] {
        let mut buffer = [0; COMM_BYTES];
        assert_eq!(lowercase(name, &mut buffer), name.to_ascii_lowercase());
    }
}

#[test]
fn a_process_name_cannot_reorder_or_break_the_row_around_it() {
    for mark in [
        '\u{61c}', '\u{200e}', '\u{200f}', '\u{202e}', '\u{2066}', '\u{2028}', '\n',
    ] {
        assert_eq!(single_line(&format!("a{mark}b")), "a b", "{mark:?}");
    }
}
