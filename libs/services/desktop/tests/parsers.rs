use stilra_desktop::{DesktopEntry, Locale, MimeGlobs, ini};

#[test]
fn ini_handles_malformed_lines_crlf_and_trailing_escapes() {
    assert!(ini::parse("").is_empty());
    let sections = ini::parse("Orphan=1\r\n[Entry]\r\n[Broken\r\n blank \r\nName = café\r\n");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].get("Orphan"), None);
    assert_eq!(sections[0].get("Name"), Some("café"));
    assert_eq!(ini::semicolon_list(";;a\\;b;;c\\"), ["a;b", "c\\"]);
    assert_eq!(ini::unescape("é\\q\\"), "é\\q\\");
}

#[test]
fn desktop_entry_handles_wrong_type_and_locale_fallback() {
    let locale = Locale::parse("sr_RS.UTF-8@latin");
    let parse = |text| DesktopEntry::parse("fixture.desktop", text, &locale);
    assert!(parse("").is_none());
    assert!(parse("[Desktop Entry]\nType=Link\nName=Wrong type").is_none());
    let entry = parse(concat!(
        "[Desktop Entry]\r\nName=Default\r\nName[sr]=Other\r\n",
        "Name[sr@latin]=Čitač\\sPDF\r\nIcon=\r\nMimeType=;;application/pdf;;\r\n"
    ))
    .unwrap();
    assert_eq!(entry.name, "Čitač PDF");
    assert_eq!(entry.icon, None);
    assert_eq!(entry.mime_types, ["application/pdf"]);
}

#[test]
fn mime_globs_handle_bad_fields_weight_overflow_and_case() {
    let globs = MimeGlobs::parse(concat!(
        "# comment\nmissing fields\n100:ignored/empty:\n",
        "99999999999999999999:overflow/fallback:*.txt\n",
        "51:text/custom:?.TXT:cs\n",
        "90:__NOGLOBS__:*.txt\n",
    ));
    assert_eq!(MimeGlobs::parse("").lookup("x.txt"), None);
    assert_eq!(globs.lookup(""), None);
    assert_eq!(globs.lookup("é.txt"), Some("overflow/fallback"));
    assert_eq!(globs.lookup("é.TXT"), Some("text/custom"));
}

#[test]
fn catalog_skips_special_and_oversized_entries_but_keeps_linked_launchers() {
    use std::{fs, os::unix::fs::symlink, process::Command, sync::mpsc};
    use stilra_desktop::Applications;
    use stilra_test::{HANG_TIMEOUT, Sandbox};

    let sandbox = Sandbox::new("desktop-limits");
    let dir = sandbox.create_dir("applications");
    let pipe = dir.join("a.desktop");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let text = "[Desktop Entry]\nType=Application\nName=Fixture\nExec=fixture\n";
    fs::write(sandbox.join("source"), text).unwrap();
    symlink(sandbox.join("source"), dir.join("valid.desktop")).unwrap();
    fs::write(
        dir.join("large.desktop"),
        format!("{text}#{}", "x".repeat(1 << 20)),
    )
    .unwrap();

    let (send, receive) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let catalog = Applications::scan(&[dir]);
        let ids = catalog
            .visible()
            .iter()
            .map(|app| app.id.clone())
            .collect::<Vec<_>>();
        send.send(ids).unwrap();
    });
    let result = receive.recv_timeout(HANG_TIMEOUT);
    if result.is_err() {
        drop(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(pipe)
                .unwrap(),
        );
    }
    worker.join().unwrap();
    assert_eq!(result.unwrap(), ["valid"]);
}

#[test]
fn mime_globs_distinguish_case_sensitive_names_and_extensions() {
    use stilra_test::Sandbox;
    let sandbox = Sandbox::new("mime-case");
    let user = sandbox.create_dir("user");
    let system = sandbox.create_dir("system");
    std::fs::write(user.join("globs2"), "50:text/user:*.log\n").unwrap();
    // Some databases also emit a folded fallback after each sensitive rule.
    std::fs::write(
        system.join("globs2"),
        concat!(
            "50:text/x-c++src:*.C:cs\n50:text/x-c++src:*.C\n",
            "50:text/x-csrc:*.c:cs\n50:text/x-csrc:*.c\n",
            "50:text/system:*.LOG:cs\n",
            "80:text/build:BUILD:cs\n50:text/plain:build\n",
            "50:text/source:*.SRC:cs\n",
        ),
    )
    .unwrap();
    let globs = MimeGlobs::from_dirs(&[user, system]);
    assert_eq!(globs.lookup("main.c"), Some("text/x-csrc"));
    assert_eq!(globs.lookup("main.C"), Some("text/x-c++src"));
    assert_eq!(globs.lookup("build.LOG"), Some("text/user"));
    assert_eq!(globs.lookup("BUILD"), Some("text/build"));
    assert_eq!(globs.lookup("Build"), Some("text/plain"));
    assert_eq!(globs.lookup("main.src"), None);
}

#[test]
fn owned_picker_uses_the_same_visible_snapshot_and_a_new_scan_sees_changes() {
    use std::fs;
    use stilra_desktop::Applications;
    use stilra_test::Sandbox;

    let sandbox = Sandbox::new("desktop-picker");
    let dir = sandbox.create_dir("applications");
    let write = |id, name, extra| {
        fs::write(
            dir.join(format!("{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec=fixture\n{extra}"),
        )
        .unwrap();
    };
    write("a", "Zebra", "");
    write("b", "ant", "");
    write("c", "Bee", "NoDisplay=true");
    write("d", "Hidden", "Hidden=true");
    let scan = || Applications::scan(std::slice::from_ref(&dir));
    let catalog = scan();
    let expected: Vec<_> = catalog
        .visible_commands()
        .map(|app| app.id.clone())
        .collect();
    assert_eq!(expected, ["b", "a"]);
    write("e", "new", "");
    fs::remove_file(dir.join("b.desktop")).unwrap();
    let ids = |catalog: Applications| {
        catalog
            .into_visible_commands()
            .into_iter()
            .map(|app| app.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(catalog), expected);
    assert_eq!(ids(scan()), ["e", "a"]);
}

#[test]
fn find_prefers_the_first_directory_for_exact_then_folded_then_suffix_ids() {
    use std::fs;
    use stilra_desktop::Applications;
    use stilra_test::Sandbox;

    let sandbox = Sandbox::new("desktop-find");
    let dirs = [sandbox.create_dir("user"), sandbox.create_dir("system")];
    let write = |dir: usize, id: &str, name: &str| {
        let text = format!("[Desktop Entry]\nType=Application\nName={name}\nExec=fixture\n");
        fs::write(dirs[dir].join(format!("{id}.desktop")), text).unwrap();
    };
    write(1, "foot", "System foot");
    write(0, "foot", "User foot");
    write(0, "Foot", "Capital");
    write(1, "org.app.Viewer", "Viewer");
    let catalog = Applications::scan(&dirs);
    let name = |id| catalog.find(id).map(|entry| entry.name);

    assert_eq!(name("foot").as_deref(), Some("User foot"));
    assert_eq!(name("Foot").as_deref(), Some("Capital"));
    assert_eq!(name("FOOT").as_deref(), Some("Capital"));
    assert_eq!(name("viewer").as_deref(), Some("Viewer"));
    assert_eq!(name("missing"), None);
}

#[test]
fn globs_delete_only_lower_directories_and_support_character_classes() {
    let sandbox = stilra_test::Sandbox::new("mime-delete");
    let dirs = [sandbox.create_dir("user"), sandbox.create_dir("system")];
    std::fs::write(
        dirs[0].join("globs2"),
        "50:text/plain:*.txt\n0:text/plain:__NOGLOBS__\n50:text/plain:*.more\n",
    )
    .unwrap();
    std::fs::write(dirs[1].join("globs2"), "90:text/plain:*.old\n50:app/lib:*.so.[0-9]*\n40:test/letters:[!a-c]β\n50:test/hyphen:[]-]\n45:test/unmatched:a[b\n").unwrap();
    let table = MimeGlobs::from_dirs(&dirs);
    for name in ["a.txt", "a.more"] {
        assert_eq!(table.lookup(name), Some("text/plain"));
    }
    for name in ["a.old", "a.so.Q", "Bβ", "__NOGLOBS__"] {
        assert_eq!(table.lookup(name), None);
    }
    for (name, mime) in [
        ("a.so.12", "app/lib"),
        ("Zβ", "test/letters"),
        ("-", "test/hyphen"),
        ("]", "test/hyphen"),
        ("a[b", "test/unmatched"),
    ] {
        assert_eq!(table.lookup(name), Some(mime), "{name}");
    }
}

#[test]
fn nested_file_ids_preserve_root_priority_and_ignore_directory_cycles() {
    let root = stilra_test::Sandbox::new("nested-desktop");
    let dirs = [root.create_dir("user"), root.create_dir("system")];
    let vendor = root.create_dir("user/vendor");
    let file = vendor.join("editor.desktop");
    std::fs::write(&file, "[Desktop Entry]\nExec=new\n").unwrap();
    std::fs::write(
        dirs[1].join("vendor-editor.desktop"),
        "[Desktop Entry]\nName=Old\nExec=old\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(&dirs[0], vendor.join("cycle")).unwrap();
    let catalog = stilra_desktop::Applications::scan(&dirs);
    let entry = catalog.find("vendor-editor").unwrap();
    assert_eq!(entry.path, file);
    assert_eq!(entry.name, "vendor-editor");
    assert_eq!(entry.id, "vendor-editor");
    assert_eq!(catalog.visible().len(), 1);
    assert!(catalog.find("editor").is_none());
}

#[test]
fn uri_schemes_do_not_replace_explicit_native_paths() {
    let entry = DesktopEntry {
        exec: Some("reader %F %U".into()),
        ..DesktopEntry::default()
    };
    for uri in ["mailto:a@example.org", "web+test:ok", "urn:uuid:123"] {
        assert_eq!(entry.command(&[uri]).unwrap(), ["reader", uri]);
        let argv = entry.file_command(std::path::Path::new(uri)).unwrap();
        assert_eq!(argv[1], uri);
    }
    assert_eq!(
        entry.command(&["file:/tmp/a%20b"]).unwrap(),
        ["reader", "/tmp/a b", "file:/tmp/a%20b"]
    );
    assert_eq!(entry.command(&["1name:file"]).unwrap()[1], "1name:file");
}
