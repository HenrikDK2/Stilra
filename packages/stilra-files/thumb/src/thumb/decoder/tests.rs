#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn entry_preserves_tokens_and_rejects_unusable_programs() {
    let executable = std::env::current_exe().unwrap();
    let name = executable.file_name().unwrap().to_str().unwrap();
    let path = [executable.parent().unwrap().to_owned()];
    let source = format!(
        "[Thumbnailer Entry]\nExec=\"{name}\" \"\" \"a\\q\" %i %u %o %s %% \"a\0b\"\nMimeType=video/test;\n"
    );
    let (mimes, argv) = parse_entry(&source, &path).unwrap();
    assert_eq!(mimes, ["video/test"]);
    assert_eq!(argv[0], executable.to_string_lossy());
    assert_eq!(&argv[1..], ["", "aq", "%i", "%u", "%o", "%s", "%%", "a\0b"]);

    for command in [
        String::new(),
        "\"\"".into(),
        "\0".into(),
        format!("{name} \"unfinished"),
        format!("{name} \"unfinished\\"),
    ] {
        let source = format!("[Thumbnailer Entry]\nExec={command}\n");
        assert_eq!(parse_entry(&source, &path), None, "{command:?}");
    }
}

#[test]
fn substitutes_placeholders_without_a_shell() {
    let job = Job {
        input: Path::new("/v/a b;rm.mkv"),
        output: Path::new("/run/out.png"),
        size: (200, 100),
        seek: None,
    };

    assert_eq!(substitute("--in=%i", &job, 200), "--in=/v/a b;rm.mkv");
    assert_eq!(substitute("%u", &job, 200), "file:///v/a%20b%3Brm.mkv");
    assert_eq!(substitute("%s%%", &job, 200), "200%");
}
