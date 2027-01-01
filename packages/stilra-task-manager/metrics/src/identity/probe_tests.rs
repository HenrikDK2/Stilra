#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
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
fn wrapped_and_interpreted_launchers_resolve_without_leaking_unrelated_scripts() {
    let root = Sandbox::new("task-faugus");
    let apps_dir = root.path().join("apps");
    fs::create_dir_all(&apps_dir).unwrap();
    install_entry(
        &apps_dir,
        "io.github.Faugus.faugus-launcher",
        "Name=Faugus Launcher\nExec=/nix/store/aaaa-faugus/bin/faugus-launcher\nIcon=faugus",
    );
    install_entry(
        &apps_dir,
        "org.example.EnvApp",
        "Name=Env App\nExec=env -i -u DISPLAY -C /tmp FOO=1 env-target --flag\nIcon=envapp",
    );
    install_entry(
        &apps_dir,
        "org.example.FlatApp",
        "Name=Flat App\nExec=flatpak run --branch=stable --arch=x86_64 org.example.FlatApp %u",
    );
    let catalog = Catalog::scan(&Applications::scan(&[apps_dir]));

    // Nix-wrapped Python Faugus Launcher with different kernel comm shapes.
    for comm in ["python3.12", ".python3.12-wra", ".faugus-launche"] {
        let proc_dir = Sandbox::new("task-faugus-proc");
        symlink(
            "/nix/store/bbbb-python3/bin/python3.12",
            proc_dir.path().join("exe"),
        )
        .unwrap();
        fs::write(
            proc_dir.path().join("cmdline"),
            b"/nix/store/bbbb-python3/bin/python3.12\0/nix/store/aaaa-faugus/bin/.faugus-launcher-wrapped\0",
        )
        .unwrap();
        let id = catalog.resolve(proc_dir.path(), comm).unwrap();
        assert_eq!(id.name, "Faugus Launcher", "{comm}");
        assert_eq!(
            id.desktop_id.as_deref(),
            Some("io.github.Faugus.faugus-launcher")
        );
    }

    // Python `-m faugus_launcher` and `faugus_launcher.py` via `_` <-> `-` matching.
    for cmdline in [
        b"/usr/bin/python3\0-u\0-m\0faugus_launcher\0".as_slice(),
        b"/usr/bin/env\0FOO=1\0python3\0/usr/share/faugus/faugus_launcher.py\0".as_slice(),
    ] {
        let proc_dir = Sandbox::new("task-faugus-py");
        fs::write(proc_dir.path().join("cmdline"), cmdline).unwrap();
        let id = catalog.resolve(proc_dir.path(), "python3").unwrap();
        assert_eq!(id.name, "Faugus Launcher");
    }

    // env and flatpak run desktop Exec unwrapping, plus renamed comm matching exe.
    let empty = Sandbox::new("task-empty-proc");
    assert_eq!(
        catalog.resolve(empty.path(), "env-target").unwrap().name,
        "Env App"
    );
    assert_eq!(
        catalog.resolve(empty.path(), "flatapp").unwrap().name,
        "Flat App"
    );

    let renamed = Sandbox::new("task-renamed-comm");
    symlink(
        "/nix/store/aaaa-faugus/bin/.faugus-launcher-wrapped",
        renamed.path().join("exe"),
    )
    .unwrap();
    assert_eq!(
        catalog.resolve(renamed.path(), "MainThread").unwrap().name,
        "Faugus Launcher"
    );

    let env_s = Sandbox::new("task-env-s");
    fs::write(
        env_s.path().join("cmdline"),
        b"/usr/bin/env\0-S\0FOO=1\0/nix/store/aaaa-faugus/bin/faugus-launcher\0",
    )
    .unwrap();
    assert_eq!(
        catalog.resolve(env_s.path(), "env").unwrap().name,
        "Faugus Launcher"
    );

    // Unrelated Python script stays Background and never leaks secrets.
    let bg = Sandbox::new("task-bg-py");
    fs::write(
        bg.path().join("cmdline"),
        b"/usr/bin/python3\0/tmp/bg-worker.py\0--secret=xyz\0",
    )
    .unwrap();
    assert!(catalog.resolve(bg.path(), "python3").is_none());

    // Inline code (-c) and non-interpreter utilities with app paths must not match.
    let inline_py = Sandbox::new("task-inline-py");
    fs::write(
        inline_py.path().join("cmdline"),
        b"/usr/bin/python3\0-c\0faugus-launcher\0",
    )
    .unwrap();
    assert!(catalog.resolve(inline_py.path(), "python3").is_none());

    let cat = Sandbox::new("task-cat");
    symlink("/usr/bin/cat", cat.path().join("exe")).unwrap();
    fs::write(
        cat.path().join("cmdline"),
        b"/usr/bin/cat\0/nix/store/aaaa-faugus/bin/faugus-launcher\0",
    )
    .unwrap();
    assert!(catalog.resolve(cat.path(), "cat").is_none());
}

#[test]
fn systemd_scopes_resolve_apps_and_ignore_terminal_scopes() {
    let root = Sandbox::new("task-scope");
    let apps_dir = root.path().join("apps");
    fs::create_dir_all(&apps_dir).unwrap();
    install_entry(
        &apps_dir,
        "io.github.Faugus.faugus-launcher",
        "Name=Faugus Launcher\nExec=/nix/store/aaaa-faugus/bin/faugus-launcher",
    );
    install_entry(
        &apps_dir,
        "kitty",
        "Name=Kitty\nExec=kitty\nCategories=System;TerminalEmulator;",
    );
    install_entry(&apps_dir, "top-tui", "Name=Top\nExec=htop\nTerminal=true");
    let catalog = Catalog::scan(&Applications::scan(&[apps_dir]));

    for cgroup in [
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-wm-io.github.Faugus.faugus\\x2dlauncher-1234abcd.scope\n",
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-flatpak-io.github.Faugus.faugus\\x2dlauncher-99.scope/app\n",
    ] {
        let proc_dir = Sandbox::new("task-scope-app");
        fs::write(proc_dir.path().join("cgroup"), cgroup).unwrap();
        let id = catalog.resolve(proc_dir.path(), "wine64-preloade").unwrap();
        assert_eq!(id.name, "Faugus Launcher");
        assert_eq!(
            id.desktop_id.as_deref(),
            Some("io.github.Faugus.faugus-launcher")
        );
    }

    // Detached background jobs inside terminal scopes must NOT appear as Terminal apps.
    for cgroup in [
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-wm-kitty-1234abcd.scope\n",
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-wm-top\\x2dtui-9999.scope\n",
    ] {
        let proc_dir = Sandbox::new("task-scope-term");
        fs::write(proc_dir.path().join("cgroup"), cgroup).unwrap();
        assert!(catalog.resolve(proc_dir.path(), "bg-daemon").is_none());
    }

    // The terminal process itself still resolves via the fast path.
    assert_eq!(catalog.resolve(root.path(), "kitty").unwrap().name, "Kitty");
}

#[test]
fn oversized_or_malformed_proc_inputs_fail_closed() {
    let root = Sandbox::new("task-hostile");
    let apps_dir = root.path().join("apps");
    fs::create_dir_all(&apps_dir).unwrap();
    install_entry(
        &apps_dir,
        "io.github.Faugus.faugus-launcher",
        "Name=Faugus Launcher\nExec=faugus-launcher",
    );
    let catalog = Catalog::scan(&Applications::scan(&[apps_dir]));

    // Truncated cmdline token exceeding 4096 bytes is discarded.
    let over_cmd = Sandbox::new("task-over-cmd");
    fs::write(
        over_cmd.path().join("cmdline"),
        format!("python3\0/{}/faugus-launcher\0", "a".repeat(4096)),
    )
    .unwrap();
    assert!(catalog.resolve(over_cmd.path(), "python3").is_none());

    // Truncated APPIMAGE entry beyond 65536 bytes is discarded.
    let over_env = Sandbox::new("task-over-env");
    fs::write(
        over_env.path().join("environ"),
        format!(
            "PAD={}\0APPIMAGE=/home/user/T3-Code.AppImage\0",
            "x".repeat(65_536)
        ),
    )
    .unwrap();
    assert!(catalog.resolve(over_env.path(), "electron").is_none());

    // Oversized cgroup line beyond 4096 bytes and malformed \xNN escapes fail closed.
    for bad_cgroup in [
        format!(
            "0::/user.slice/{}/app.slice/app-wm-io.github.Faugus.faugus\\x2dlauncher-1.scope\n",
            "x".repeat(4096)
        ),
        "0::/user.slice/app.slice/app-wm-bad\\xzz-1.scope\n".into(),
        "0::/user.slice/app.slice/app-wm-bad\\x00id-1.scope\n".into(),
    ] {
        let bad_cg = Sandbox::new("task-bad-cg");
        fs::write(bad_cg.path().join("cgroup"), bad_cgroup).unwrap();
        assert!(catalog.resolve(bad_cg.path(), "unknown").is_none());
    }
}

#[test]
fn login_shells_openers_python_flags_modules_double_wraps_and_collisions() {
    let root = Sandbox::new("task-review-reg");
    let apps_dir = root.path().join("apps");
    fs::create_dir_all(&apps_dir).unwrap();
    install_entry(
        &apps_dir,
        "io.github.Faugus.faugus-launcher",
        "Name=Faugus Launcher\nExec=/nix/store/aaaa-faugus/bin/faugus-launcher",
    );
    install_entry(&apps_dir, "firefox", "Name=Firefox\nExec=firefox");
    install_entry(&apps_dir, "main", "Name=Main App\nExec=main");
    install_entry(&apps_dir, "one.Editor", "Name=First\nExec=/usr/bin/editor");
    install_entry(&apps_dir, "two.Editor", "Name=Second\nExec=editor");
    let catalog = Catalog::scan(&Applications::scan(&[apps_dir]));

    // Login shell inline command, openers, java, combined Python -c flags, and pkg.sub.main.
    for (comm, exe, cmdline) in [
        ("bash", "/bin/bash", "-bash\0-c\0faugus-launcher\0"),
        ("bash", "/bin/bash", "custom-sh\0-c\0faugus-launcher\0"),
        (
            "xdg-open",
            "/usr/bin/xdg-open",
            "xdg-open\0/home/u/firefox\0",
        ),
        ("gio", "/usr/bin/gio", "gio\0open\0/home/u/firefox\0"),
        ("java", "/usr/bin/java", "java\0-jar\0/home/u/firefox\0"),
        (
            "python3",
            "/usr/bin/python3",
            "python3\0-uc\0faugus-launcher\0",
        ),
        (
            "python3",
            "/usr/bin/python3",
            "python3\0-Bc\0faugus-launcher\0",
        ),
        (
            "python3",
            "/usr/bin/python3",
            "python3\0-Ic\0faugus-launcher\0",
        ),
        ("python3", "/usr/bin/python3", "python3\0-m\0pkg.sub.main\0"),
        ("editor", "/usr/bin/editor", "/usr/bin/editor\0"),
    ] {
        let proc_dir = Sandbox::new("task-reg-none");
        symlink(exe, proc_dir.path().join("exe")).unwrap();
        fs::write(proc_dir.path().join("cmdline"), cmdline.as_bytes()).unwrap();
        assert!(
            catalog.resolve(proc_dir.path(), comm).is_none(),
            "unexpected match for comm={comm} exe={exe}"
        );
    }

    // Double-wrapped Nix binary resolves cleanly via exe or Python cmdline.
    let dbl_exe = Sandbox::new("task-dbl-exe");
    symlink(
        "/nix/store/aaaa-faugus/bin/..faugus-launcher-wrapped-wrapped",
        dbl_exe.path().join("exe"),
    )
    .unwrap();
    assert_eq!(
        catalog
            .resolve(dbl_exe.path(), "..faugus-launch")
            .unwrap()
            .name,
        "Faugus Launcher"
    );

    let dbl_py = Sandbox::new("task-dbl-py");
    fs::write(
        dbl_py.path().join("cmdline"),
        b"/usr/bin/python3\0/nix/store/aaaa-faugus/bin/..faugus-launcher-wrapped-wrapped\0",
    )
    .unwrap();
    assert_eq!(
        catalog.resolve(dbl_py.path(), "python3").unwrap().name,
        "Faugus Launcher"
    );
}
