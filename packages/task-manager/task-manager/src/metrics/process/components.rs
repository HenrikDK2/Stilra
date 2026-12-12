use super::*;
use crate::{App, DEFAULT_SIZE, Snapshot, TextEdit};
use std::{fs, os::unix::fs::symlink};
use stilra_test::Sandbox;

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
    read_directory(
        File::open(path).unwrap(),
        pid,
        1000,
        &Catalog::default(),
        &mut vec![],
    )
    .unwrap()
    .0
}

#[test]
fn stilra_search_identifies_packaged_components_without_hiding_foreign_or_unverifiable_rows() {
    let mut processes = Vec::new();
    for (index, (name, comm)) in [
        ("wm", ".wm-wrapped"),
        ("panel", ".panel-wrapped"),
        ("wallpaper", "wallpaper"),
    ]
    .into_iter()
    .enumerate()
    {
        let pid = 5700 + index as u32;
        let version = env!("CARGO_PKG_VERSION");
        let store = "/nix/store/0123456789abcdfghijklmnpqrsvwxyz";
        let exe = format!("{store}-{name}-{version}/bin/{comm}");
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
            Some(&format!("{store}-other-{version}/bin/{comm}")),
        ));
    }
    let mut app = App::new(DEFAULT_SIZE);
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
    let visible: Vec<_> = (0..app.visible.len()).map(|i| app.row(i).key.pid).collect();
    assert_eq!(visible, [5700, 5701, 5702, 5710, 5711, 5712]);
}
