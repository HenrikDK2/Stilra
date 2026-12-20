use super::*;
use std::os::unix::fs::PermissionsExt;

fn temp() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "stilra-shown-{}-{}",
        std::process::id(),
        stilra_os::random::hex(8).unwrap()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn remembers_per_output_newest_first() {
    let file = temp().join("state").join("wallpaper-shown");

    remember_in(&file, "DP-1", Path::new("/pictures/a.png")).unwrap();
    remember_in(&file, "HDMI-A-1", Path::new("/pictures/b.png")).unwrap();
    remember_in(&file, "DP-1", Path::new("/pictures/c.png")).unwrap();

    let entries = load(&file);
    assert_eq!(entries[0], ("DP-1".into(), "/pictures/c.png".into()));
    assert_eq!(entries.len(), 2);
    assert_eq!(lookup(&entries, "HDMI-A-1"), Some("/pictures/b.png".into()));
    // A new output starts from the newest picture.
    assert_eq!(lookup(&entries, "eDP-1"), Some("/pictures/c.png".into()));
    assert_eq!(lookup(&[], "eDP-1"), None);

    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn refuses_and_skips_malformed_entries() {
    let file = temp().join("wallpaper-shown");

    assert!(remember_in(&file, "", Path::new("/a.png")).is_err());
    assert!(remember_in(&file, "DP\t1", Path::new("/a.png")).is_err());
    assert!(remember_in(&file, "DP-1", Path::new("relative.png")).is_err());
    assert!(remember_in(&file, "DP-1", Path::new("/a\nb.png")).is_err());
    assert!(!file.exists());

    let text = "DP-1\t/ok.png\nno tab\n\t/empty-name.png\nHDMI\trelative\n";
    assert_eq!(parse(text), vec![("DP-1".into(), "/ok.png".into())]);
}

#[test]
fn caps_entries_and_size() {
    let dir = temp();
    let file = dir.join("wallpaper-shown");

    for index in 0..MAX_ENTRIES + 4 {
        remember_in(&file, &format!("out-{index}"), Path::new("/a.png")).unwrap();
    }
    assert_eq!(load(&file).len(), MAX_ENTRIES);

    let huge = dir.join("huge");
    std::fs::write(&huge, "DP-1\t/a.png\n".repeat(10_000)).unwrap();
    assert!(load(&huge).is_empty());
}

#[test]
fn concurrent_outputs_keep_all_entries() {
    let file = temp().join("wallpaper-shown");
    let gate = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for i in 0..8 {
            let (gate, file) = (&gate, &file);
            scope.spawn(move || {
                gate.wait();
                remember_in(file, &format!("DP-{i}"), Path::new("/image.png")).unwrap();
            });
        }
    });
    assert_eq!(load(&file).len(), 8);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}
