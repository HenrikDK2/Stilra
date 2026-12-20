use std::{env, fs, path::Path, process::Command};
use stilra_desktop::{Applications, MimeHandlers};
use stilra_test::Sandbox;

#[test]
fn document_handler_priority() {
    if env::var_os("STILRA_TEST_DOCUMENT_HANDLER").is_none() {
        let sandbox = Sandbox::new("document-handler");
        let mut child = Command::new(env::current_exe().unwrap());
        sandbox
            .apply_xdg(&mut child)
            .args(["--exact", "document_handler_priority"])
            .env("XDG_CURRENT_DESKTOP", "Fixture")
            .env("XDG_DATA_DIRS", sandbox.join("system-data"))
            .env("XDG_CONFIG_DIRS", sandbox.join("system-config"))
            .env("STILRA_TEST_DOCUMENT_HANDLER", "1")
            .env("PATH", sandbox.create_dir("bin"))
            .current_dir(sandbox.path());
        assert!(child.status().unwrap().success());
        return;
    }

    check_handlers();
}

fn check_handlers() {
    fs::create_dir("data/applications").unwrap();
    let executable = env::current_exe().unwrap();
    std::os::unix::fs::symlink(&executable, "bin/test-reader").unwrap();
    let desktop = |id: &str, fields: &str| {
        fs::write(
            format!("data/applications/{id}.desktop"),
            format!("[Desktop Entry]\nType=Application\nName={id}\n{fields}\n"),
        )
        .unwrap();
    };
    desktop("only", "Exec=test-reader\nOnlyShowIn=Other;");
    desktop("except", "Exec=test-reader\nNotShowIn=Fixture;");
    desktop("shown", "Exec=test-reader\nOnlyShowIn=Fixture;");
    let menu = Applications::installed();
    assert!(menu.find("only").is_some());
    assert!(menu.find("except").is_some());
    assert_eq!(
        menu.visible_commands()
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>(),
        ["shown"]
    );
    fs::create_dir("data/mime").unwrap();
    fs::write("data/mime/globs2", "50:application/pdf:*.pdf\n").unwrap();
    let globs = stilra_desktop::MimeGlobs::installed();
    let pdf = globs.lookup("a b.pdf").unwrap();
    check_inference(&desktop, pdf, &executable);
    let selected = || resolve(pdf).map(|app| app.id);
    assert_eq!(selected(), None);
    add_stale_entries(&desktop);
    assert_eq!(selected(), None);
    std::os::unix::fs::symlink(&executable, "bin/firefox").unwrap();
    desktop(
        "firefox",
        "Exec=firefox %U\nTerminal=false\nCategories=Network;WebBrowser;\nMimeType=text/html;application/pdf;x-scheme-handler/https;",
    );
    let app = resolve(pdf).unwrap();
    assert_eq!(app.id, "firefox");
    assert_eq!(
        app.file_command(Path::new("/a b.pdf")).unwrap(),
        ["firefox", "file:///a%20b.pdf"]
    );
    let config = "config/mimeapps.list";
    assert!(!Path::new(config).exists());
    desktop(
        "reader",
        &format!(
            "Exec=\"{}\" %F\nMimeType=application/pdf;",
            executable.display()
        ),
    );
    check_preferences(pdf, config);
}

fn check_inference(desktop: &impl Fn(&str, &str), pdf: &str, executable: &Path) {
    for mime in [
        "application/x-desktop",
        "application/x-executable",
        "application/x-sharedlib",
        "application/java-archive",
        "text/x-python",
        "application/x-shellscript",
        "application/octet-stream",
    ] {
        desktop(
            "untrusted",
            &format!("Exec=test-reader %f\nMimeType={mime};"),
        );
        assert!(resolve(mime).is_none(), "{mime}");
    }
    for mime in [
        "text/markdown",
        "text/csv",
        "image/png",
        "video/mp4",
        "audio/ogg",
    ] {
        desktop("media", &format!("Exec=test-reader %f\nMimeType={mime};"));
        assert_eq!(resolve(mime).unwrap().id, "media");
    }
    std::os::unix::fs::symlink(executable, "bin/sh").unwrap();
    for command in [
        "sh -c %f",
        "sh -c \"read %f\"",
        "sh %f",
        "test-reader",
        "test-reader %f %U",
        "test-reader --input=%f",
        "test-reader -c %u",
    ] {
        desktop("command", &format!("Exec={command}\nMimeType={pdf};"));
        assert!(resolve(pdf).is_none(), "{command}");
    }
}

fn add_stale_entries(desktop: &impl Fn(&str, &str)) {
    desktop(
        "broken",
        "Exec=/missing/program %f\nMimeType=application/pdf;",
    );
    desktop(
        "disabled",
        "TryExec=missing\nExec=test-reader %f\nMimeType=application/pdf;",
    );
    desktop("invalid", "Exec=test-reader %Z\nMimeType=application/pdf;");
    desktop(
        "unclosed",
        "Exec=test-reader \"%f\nMimeType=application/pdf;",
    );
    desktop("bad", "Exec=%f\nMimeType=application/pdf;");
    desktop("absent", "Exec=missing %f\nMimeType=application/pdf;");
    desktop(
        "deleted",
        "Hidden=true\nExec=test-reader %f\nMimeType=application/pdf;",
    );
}

fn resolve(mime: &str) -> Option<stilra_desktop::DesktopEntry> {
    let apps = Applications::installed();
    let (handlers, fallback) = MimeHandlers::for_file(&apps, mime);
    handlers.default.or(fallback).cloned()
}

fn check_preferences(pdf: &str, config: &str) {
    let selected = || resolve(pdf).map(|app| app.id);
    let check = |content: &str, expected: &str| {
        fs::write(config, content).unwrap();
        assert_eq!(selected().as_deref(), Some(expected));
        assert_eq!(fs::read_to_string(config).unwrap(), content);
    };
    check(
        "[Default Applications]\napplication/pdf=gone.desktop;broken.desktop;",
        "firefox",
    );
    check(
        "[Default Applications]\napplication/pdf=broken.desktop;reader.desktop;",
        "reader",
    );
    // The catch-all type's default is for unknown files only, never inherited.
    check(
        "[Default Applications]\napplication/octet-stream=reader.desktop;",
        "firefox",
    );
    check(
        "[Added Associations]\napplication/pdf=reader.desktop;",
        "reader",
    );
    check(
        "[Removed Associations]\napplication/pdf=firefox.desktop;",
        "reader",
    );

    // Desktop-specific lists can set defaults but cannot alter associations.
    let desktop = "config/fixture-mimeapps.list";
    fs::write(
        desktop,
        "[Added Associations]\napplication/pdf=reader.desktop;\n\
         [Removed Associations]\napplication/pdf=firefox.desktop;\n",
    )
    .unwrap();
    check("", "firefox");
    fs::write(
        desktop,
        "[Default Applications]\napplication/pdf=reader.desktop;\n",
    )
    .unwrap();
    check(
        "[Default Applications]\napplication/pdf=firefox.desktop;\n",
        "reader",
    );
}
