use super::*;

fn entry(id: &str) -> DesktopEntry {
    DesktopEntry {
        id: id.into(),
        path: std::path::Path::new("/usr/share/applications").join(format!("{id}.desktop")),
        name: "Editor".into(),
        icon: Some("edit".into()),
        exec: Some("editor %F".into()),
        terminal: true,
        mime_types: vec!["text/plain".into()],
        pin_source_id: Some("orig".into()),
        ..DesktopEntry::default()
    }
    .with_search_terms(
        Some("Text Editor".into()),
        vec!["text".into(), "code".into()],
    )
}

#[test]
fn entries_round_trip() {
    let entries = vec![entry("a"), entry("b")];
    let dirs = vec![(PathBuf::from("/x"), State::Absent)];
    let blob = encode(dirs.len(), &dirs, &[], &entries);
    let parsed = decode(&blob, &[PathBuf::from("/x")]).unwrap();

    assert_eq!(parsed.entries, entries);
    assert_eq!(parsed.entries[1].pin_source_id.as_deref(), Some("orig"));
    assert!(decode(&blob, &[PathBuf::from("/y")]).is_none());
    assert!(decode(&blob[..blob.len() - 1], &[PathBuf::from("/x")]).is_none());
}

#[test]
fn cached_catalog_holds_until_an_input_changes() {
    use std::{
        fs,
        time::{Duration, SystemTime},
    };

    let sandbox = stilra_test::Sandbox::new("app-cache");
    let dir = sandbox.create_dir("applications");
    let file = dir.join("editor.desktop");
    let text = "[Desktop Entry]\nType=Application\nName=Editor\nExec=editor\n";
    fs::write(&file, text).unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    for path in [&file, &dir] {
        fs::File::open(path).unwrap().set_modified(old).unwrap();
    }

    let dirs = vec![dir];
    let catalog = Catalog::build(&dirs);
    let parsed = decode(&catalog.blob, &dirs).unwrap();
    assert!(parsed.holds());
    assert_eq!(parsed.entries, Catalog::build(&dirs).entries);
    assert_eq!(parsed.entries[0].name, "Editor");

    fs::write(&file, text.replace("Editor", "Writer")).unwrap();
    assert!(!parsed.holds());
    assert_eq!(Catalog::build(&dirs).entries[0].name, "Writer");
}

#[test]
fn a_valid_replacement_snapshot_supersedes_an_older_served_list() {
    let sandbox = stilra_test::Sandbox::new("nested-cache");
    let root = sandbox.create_dir("apps");
    let vendor = sandbox.create_dir("apps/vendor");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let file = vendor.join("editor.desktop");
    std::fs::write(&file, "[Desktop Entry]\nName=Fresh\nExec=editor").unwrap();
    for path in [&file, &vendor, &root] {
        std::fs::File::open(path)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }

    let dirs = [root];
    let catalog = Catalog::build(&dirs);
    let parsed = decode(&catalog.blob, &dirs).unwrap();
    assert!(parsed.holds());
    assert_eq!(
        reconcile(Some(&catalog.blob), &dirs, &[]).unwrap()[0].name,
        "Fresh"
    );
    assert!(reconcile(Some(&catalog.blob), &dirs, &parsed.entries).is_none());
    std::fs::write(vendor.join("new.desktop"), "").unwrap();
    assert!(!parsed.holds());
}
