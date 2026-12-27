use super::*;
use crate::{Scope, table::Kind};
use std::os::unix::fs::symlink;
use stilra_test::Sandbox;

fn install_entry(path: &Path, id: &str, body: &str) {
    fs::write(
        path.join(format!("{id}.desktop")),
        format!("[Desktop Entry]\nType=Application\n{body}\n"),
    )
    .unwrap();
}

#[test]
fn appimage_without_desktop_file_classifies_and_groups_electron_tree() {
    let root = Sandbox::new("task-appimage");
    let proc_dir = root.path();
    fs::write(
        proc_dir.join("environ"),
        b"HOME=/home/user\0APPIMAGE=/home/user/T3-Code-0.1.4-x86_64.AppImage\0",
    )
    .unwrap();
    let catalog = Catalog::default();

    let main_id = catalog.resolve(proc_dir, "t3code").unwrap();
    let child_id = catalog.resolve(proc_dir, "electron").unwrap();
    assert_eq!(main_id.name, "T3 Code");
    assert_eq!(child_id.name, "T3 Code");
    assert_eq!(main_id.desktop_id, None);
    assert!(main_id.is_application());
    assert!(child_id.is_application());
    assert_eq!(main_id.group_key, child_id.group_key);

    // Multi-process Electron AppImage collapses into one group row, while
    // a distinct AppImage launched underneath splits into its own top-level row.
    let other_dir = Sandbox::new("task-appimage-other");
    fs::write(
        other_dir.path().join("environ"),
        b"APPIMAGE=/home/user/Notes-v2.0.1-beta.1-amd64.AppImage\0",
    )
    .unwrap();
    let other_id = catalog.resolve(other_dir.path(), "electron").unwrap();
    assert_eq!(other_id.name, "Notes");

    let mut app = crate::tests::fixture();
    let mut snapshot = app.snapshot.clone();
    snapshot.processes.truncate(4);
    for (row, (name, parent, id)) in snapshot.processes.iter_mut().zip([
        ("t3code", 1, Some(main_id)),
        ("electron", 2_000_000, Some(child_id)),
        ("helper", 2_000_001, None),
        ("electron", 2_000_000, Some(other_id)),
    ]) {
        row.name = name.into();
        row.parent_pid = parent;
        row.scope = if id.as_ref().is_some_and(|i| i.is_application()) {
            Scope::Application
        } else {
            Scope::Background
        };
        row.identity = id;
    }

    app.filter = 1;
    app.received(snapshot);
    assert_eq!(app.visible.len(), 2);
    let group_row = app
        .visible
        .iter()
        .find(|row| matches!(row.kind, Kind::Group(_)))
        .expect("T3 Code should form one application group");
    let Kind::Group(summary) = &group_row.kind else {
        unreachable!();
    };

    assert_eq!(summary.totals.display_name(), "T3 Code");
    assert_eq!(summary.count, 3);
}

#[test]
fn pinned_appimage_resolves_to_its_desktop_entry_and_exe_or_runner_work() {
    let root = Sandbox::new("task-appimage-pin");
    let apps_dir = root.path().join("apps");
    let proc_dir = root.path().join("proc");
    fs::create_dir_all(&apps_dir).unwrap();
    fs::create_dir_all(&proc_dir).unwrap();
    install_entry(
        &apps_dir,
        "stilra-pin-0123456789abcdef",
        "Name=T3 Code\nExec=\"/home/user/T3-Code.AppImage\"\nIcon=/tmp/t3.png\nNoDisplay=false",
    );
    let catalog = Catalog::scan(&Applications::scan(&[apps_dir]));

    fs::write(
        proc_dir.join("environ"),
        b"APPIMAGE=/home/user/T3-Code.AppImage\0",
    )
    .unwrap();
    let pinned = catalog.resolve(&proc_dir, "electron").unwrap();
    assert_eq!(pinned.name, "T3 Code");
    assert_eq!(
        pinned.desktop_id.as_deref(),
        Some("stilra-pin-0123456789abcdef")
    );
    assert_eq!(catalog.icons["stilra-pin-0123456789abcdef"], "/tmp/t3.png");

    // Unpinned AppImage launched via appimage-run without APPIMAGE env.
    let run_dir = root.path().join("proc-run");
    fs::create_dir_all(&run_dir).unwrap();
    fs::write(
        run_dir.join("cmdline"),
        b"/run/current-system/sw/bin/appimage-run\0-w\0/home/user/My_Tool-1.2.3-aarch64.AppImage\0",
    )
    .unwrap();
    let run_id = catalog.resolve(&run_dir, "appimage-run").unwrap();
    assert_eq!(run_id.name, "My Tool");
    assert!(run_id.is_application());
    assert_eq!(run_id.desktop_id, None);

    // Direct .AppImage exe symlink without APPIMAGE env.
    let exe_dir = root.path().join("proc-exe");
    fs::create_dir_all(&exe_dir).unwrap();
    symlink(
        "/home/user/Obsidian-1.5.12-x86_64.AppImage",
        exe_dir.join("exe"),
    )
    .unwrap();
    let exe_id = catalog.resolve(&exe_dir, "Obsidian-1.5.12").unwrap();
    assert_eq!(exe_id.name, "Obsidian");
    assert!(exe_id.is_application());

    // Cleaned AppImage name matches a desktop entry even when Exec path differs.
    let named_apps = root.path().join("named-apps");
    fs::create_dir_all(&named_apps).unwrap();
    install_entry(&named_apps, "t3-code", "Name=T3 Code Desktop\nExec=t3-code");
    let named_catalog = Catalog::scan(&Applications::scan(&[named_apps]));
    let by_name_dir = root.path().join("proc-by-name");
    fs::create_dir_all(&by_name_dir).unwrap();
    fs::write(
        by_name_dir.join("environ"),
        b"APPIMAGE=/home/user/T3-Code-0.1.4-x86_64.AppImage\0",
    )
    .unwrap();
    let matched = named_catalog.resolve(&by_name_dir, "electron").unwrap();
    assert_eq!(matched.name, "T3 Code Desktop");
    assert_eq!(matched.desktop_id.as_deref(), Some("t3-code"));

    // Display-name cleanup preserves fallback if stripping empties the stem.
    assert_eq!(
        appimage::clean_display_name("-0.1.2-x86_64.AppImage"),
        "-0.1.2-x86_64"
    );
}
