use crate::{App, DEFAULT_SIZE, Process, Scope, Snapshot, TextEdit};
use std::{
    fs::{self, File},
    os::unix::fs::symlink,
};
use stilra_test::Sandbox;
use task_metrics::{identity::Catalog, process::read_directory_process};

fn observation(pid: u32, comm: &str, uid: u32, executable: Option<&str>) -> Process {
    let root = Sandbox::new("task-component");
    let path = root.path();
    if let Some(executable) = executable {
        symlink(executable, path.join("exe")).unwrap();
    }
    fs::write(path.join("cmdline"), "other\0--title=stilra\0").unwrap();
    fs::write(
        path.join("status"),
        format!("Uid: {uid} {uid} {uid} {uid}\nVmRSS: 512 kB\n"),
    )
    .unwrap();
    fs::write(
        path.join("stat"),
        format!("{pid} ({comm}) S 1 2 3 4 5 0 7 8 9 10 101 20 30 40 19 0 9 0 12345 0"),
    )
    .unwrap();
    read_directory_process(
        File::open(path).unwrap(),
        pid,
        1000,
        &Catalog::default(),
        &mut vec![],
    )
    .unwrap()
}

#[test]
fn stilra_search_identifies_packaged_components_without_hiding_foreign_or_unverifiable_rows() {
    let mut processes = Vec::new();
    // Linux cuts comm to 15 bytes; exe keeps the full binary name.
    for (index, (name, binary, comm)) in [
        ("stilra-wm", ".stilra-wm-wrapped", ".stilra-wm-wrap"),
        ("stilra-panel", ".stilra-panel-wrapped", ".stilra-panel-w"),
        ("stilra-wallpaper", "stilra-wallpaper", "stilra-wallpape"),
    ]
    .into_iter()
    .enumerate()
    {
        let pid = 5700 + index as u32;
        let version = env!("CARGO_PKG_VERSION");
        let store = "/nix/store/0123456789abcdfghijklmnpqrsvwxyz";
        let exe = format!("{store}-{name}-{version}/bin/{binary}");
        processes.push(observation(pid, comm, 1000, Some(&exe)));
        processes.push(observation(pid + 10, comm, 1001, Some(&exe)));
        processes.push(observation(pid + 20, comm, 1001, None));
        processes.push(observation(
            pid + 30,
            name,
            1000,
            Some(&format!("/usr/bin/{name}")),
        ));
        processes.push(observation(
            pid + 40,
            comm,
            1000,
            Some(&format!("{store}-other-{version}/bin/{binary}")),
        ));
    }
    // Only the packaged nix binaries carry the alias; the names now say stilra anyway.
    let packaged: Vec<_> = processes
        .iter()
        .filter(|process| process.packaged_component)
        .map(|process| process.key.pid)
        .collect();
    assert_eq!(packaged, [5700, 5710, 5701, 5711, 5702, 5712]);
    let mut app = App::new(DEFAULT_SIZE);
    app.filter = 0;
    app.received(Snapshot {
        processes,
        ..Snapshot::default()
    });
    assert_eq!(app.visible.len(), 15);
    for pid in [5710, 5711, 5712, 5720, 5721, 5722] {
        app.query = TextEdit::new(pid.to_string(), 0);
        app.rebuild(true);
        assert_eq!(app.visible.len(), 1);
        let row = app.row(0);
        assert_eq!(row.key.pid, pid);
        assert_eq!(row.memory, 512 * 1024);
        assert_eq!(row.scope, Scope::System);
        assert!(row.protected());
    }
    app.query = TextEdit::new("STILRA".into(), 0);
    app.rebuild(true);
    assert_eq!(app.visible.len(), 15);
}

#[test]
fn applications_disclose_descendants_without_selecting_hidden_processes() {
    use stilra_app::{keymap as key, wl::KeyEvent};
    let root = Sandbox::new("application-family");
    let path = root.path();
    fs::write(path.join("status"), "Uid: 1000 1000 1000 1000\n").unwrap();
    let mut processes = Vec::new();
    for (pid, parent, name) in [
        (5000, 1, "Browser"),
        (5001, 5000, "Web Content"),
        (5002, 5001, "Worker"),
    ] {
        fs::write(
            path.join("stat"),
            format!("{pid} ({name}) S {parent} 2 3 4 5 0 7 8 9 10 101 20 30 40 19 0 9 0 12345 0"),
        )
        .unwrap();
        let mut row = read_directory_process(
            File::open(path).unwrap(),
            pid,
            1000,
            &Catalog::default(),
            &mut vec![],
        )
        .unwrap();
        if pid == 5000 {
            row.scope = Scope::Application;
        }
        processes.push(row);
    }
    let mut app = App::new(DEFAULT_SIZE);
    app.filter = 0;
    app.received(Snapshot {
        processes,
        ..Snapshot::default()
    });
    let press = |app: &mut App, sym| {
        app.key_event(KeyEvent {
            key: 0,
            sym,
            text: None,
            mods: key::NONE,
            repeated: false,
        });
    };
    assert_eq!(app.visible.len(), 3);
    app.focus = crate::Hit::Filter(1);
    press(&mut app, key::ENTER);
    assert_eq!(app.visible.len(), 1);
    press(&mut app, key::DOWN);
    press(&mut app, key::DOWN);
    press(&mut app, key::RIGHT);
    assert_eq!(app.visible.len(), 4, "summary, main, child and grandchild");
    assert_eq!(app.count(), 0);
    app.select_all();
    let targets: Vec<_> = app.targets().map(|p| p.key.pid).collect();
    assert_eq!(targets, [5000, 5001, 5002]);
    press(&mut app, key::LEFT);
    assert_eq!(app.visible.len(), 1);
    assert_eq!(app.count(), 0);
    press(&mut app, key::DELETE);
    assert!(app.dialog.is_none());
    app.query = TextEdit::new("5002".into(), 0);
    app.rebuild(true);
    assert_eq!(app.visible.len(), 1);
    assert_eq!(app.row(0).key.pid, 5002);
}
