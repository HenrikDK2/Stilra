//! A fixture applications directory and MIME database, queried like a panel and a file manager do.

use std::{fs, path::Path};
use stilra_desktop::{Applications, DesktopEntry, Locale, MimeGlobs};
use stilra_test::Sandbox;

const GLOBS: &str = "\
# comment
50:text/plain:*.txt
50:image/png:*.png
80:application/x-compressed-tar:*.tar.gz
50:application/gzip:*.gz
50:text/x-makefile:Makefile
50:image/x-lowercase-only:*.RAW:cs
50:text/x-readme:README*
";

const EDITOR: &str = "\
[Desktop Entry]
Type=Application
Name=Editor
Name[de]=Bearbeiter
Name[de_AT]=Bearbeiter AT
Icon=editor
Exec=editor --title \"My \\\"Ed\\\"\" --icon-name=%c %F
MimeType=text/plain;text/markdown;
StartupWMClass=editor-main
";

const HELPER: &str = "\
[Desktop Entry]
Type=Application
Name=Helper
NoDisplay=true
Icon=helper
Exec=helper %u
MimeType=text/plain;
";

const GONE: &str = "[Desktop Entry]\nType=Application\nName=Gone\nHidden=true\nExec=gone\n";
const LINK: &str = "[Desktop Entry]\nType=Link\nName=Link\nURL=https://example.org\n";

fn install(directory: &Path) {
    fs::write(directory.join("org.example.Editor.desktop"), EDITOR).unwrap();
    fs::write(directory.join("helper.desktop"), HELPER).unwrap();
    fs::write(directory.join("gone.desktop"), GONE).unwrap();
    fs::write(directory.join("link.desktop"), LINK).unwrap();
}

fn applications_in(directory: &Path, locale: &str) -> Applications {
    Applications::scan(&[directory.to_path_buf()]).with_locale(Locale::parse(locale))
}

/// File name suffix, case, StartupWMClass; entries that are not applications never match.
fn assert_lookup(applications: &Applications) {
    assert_eq!(
        applications.find("Editor").unwrap().id,
        "org.example.Editor"
    );
    assert_eq!(
        applications.find("EDITOR-MAIN").unwrap().id,
        "org.example.Editor"
    );
    assert!(applications.find("unknown").is_none());
    assert!(applications.find("link").is_none());
    assert_eq!(
        applications.icon_name("editor-main").as_deref(),
        Some("editor")
    );
}

/// Name falls back from de_AT to de to the plain key.
fn assert_names(directory: &Path) {
    let austrian = applications_in(directory, "de_AT.UTF-8");
    assert_eq!(austrian.find("editor-main").unwrap().name, "Bearbeiter AT");

    let german = applications_in(directory, "de");
    assert_eq!(german.find("editor-main").unwrap().name, "Bearbeiter");
    assert_eq!(german.find("helper").unwrap().name, "Helper");
}

/// Menus skip NoDisplay and Hidden; handlers for a type are still found.
fn assert_menu(applications: &Applications) {
    let names: Vec<&str> = applications
        .visible()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();

    assert_eq!(names, ["Bearbeiter AT"]);
    assert!(applications.find("helper").unwrap().no_display);
    assert_eq!(applications.for_mime("text/markdown").len(), 1);
    assert!(applications.for_mime("image/png").is_empty());
}

fn assert_commands(editor: &DesktopEntry, helper: &DesktopEntry) {
    let targets = [
        "/tmp/a b.txt",
        "file:///tmp/c%20d.txt",
        "https://example.org/x",
    ];

    assert_eq!(
        editor.command(&targets).unwrap(),
        [
            "editor",
            "--title",
            "My \"Ed\"",
            "--icon-name=Bearbeiter AT",
            "/tmp/a b.txt",
            "/tmp/c d.txt",
        ]
    );
    assert_eq!(editor.command(&[]).unwrap().len(), 4);
    assert!(editor.takes_files());
    assert_eq!(
        helper.command(&["/tmp/a b"]).unwrap(),
        ["helper", "file:///tmp/a%20b"]
    );
}

/// Longest and heaviest glob wins; case-sensitive rules respect case.
fn assert_mime(globs: &MimeGlobs) {
    assert_eq!(globs.lookup("notes.TXT"), Some("text/plain"));
    assert_eq!(
        globs.lookup("backup.tar.gz"),
        Some("application/x-compressed-tar")
    );
    assert_eq!(globs.lookup("backup.gz"), Some("application/gzip"));
    assert_eq!(globs.lookup("Makefile"), Some("text/x-makefile"));
    assert_eq!(globs.lookup("makefile"), Some("text/x-makefile"));
    assert_eq!(globs.lookup("photo.RAW"), Some("image/x-lowercase-only"));
    assert_eq!(globs.lookup("photo.raw"), None);
    assert_eq!(globs.lookup("README.md"), Some("text/x-readme"));
    assert_eq!(globs.lookup("archive"), None);
}

#[test]
fn applications_and_mime_flow() {
    let sandbox = Sandbox::new("stilra-desktop");
    let applications_dir = sandbox.create_dir("applications");
    let mime_dir = sandbox.create_dir("mime");
    install(&applications_dir);
    fs::write(mime_dir.join("globs2"), GLOBS).unwrap();

    let applications = applications_in(&applications_dir, "de_AT.UTF-8");
    assert_lookup(&applications);
    assert_names(&applications_dir);
    assert_menu(&applications);

    let editor = applications.find("editor-main").unwrap();
    let helper = applications.find("helper").unwrap();
    assert_commands(&editor, &helper);

    assert_mime(&MimeGlobs::from_dirs(&[mime_dir]));
}
