use std::{fs, path::Path};
use stilra_desktop::Applications;
use stilra_test::Sandbox;
use task_metrics::{Scope, identity::Catalog};
use task_views::table::Kind;

fn install(path: &Path, id: &str, name: &str, exec: &str) {
    fs::write(
        path.join(format!("{id}.desktop")),
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n"),
    )
    .unwrap();
}

#[test]
fn same_launcher_through_a_helper_groups_without_absorbing_another_application() {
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
    assert!(matches!(&app.visible[0].kind, Kind::Group(summary) if summary.count == 3));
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
