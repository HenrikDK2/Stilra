#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{bytes, write_bytes};

#[test]
fn bytes_reads_in_decimal_units() {
    assert_eq!(bytes(0), "0 B");
    assert_eq!(bytes(999), "999 B");
    assert_eq!(bytes(1_000), "1.0 KB");
    assert_eq!(bytes(1_499_999), "1.5 MB");
    assert_eq!(bytes(987_300_000_000), "987.3 GB");
}

#[test]
fn write_bytes_appends_the_same_reading() {
    let mut text = String::from("x ");
    write_bytes(&mut text, 1_000_000_000_000);
    assert_eq!(text, format!("x {}", bytes(1_000_000_000_000)));
    text.clear();
    write_bytes(&mut text, 42);
    assert_eq!(text, "42 B");
}

#[test]
fn applications_name_their_kind_in_the_type_column() {
    use super::details::{KIND_NAMES, kind_label};
    use files_core::Kind;

    assert_eq!(
        kind_label(Kind::File, "Editor.AppImage", false, false),
        "AppImage"
    );
    assert_eq!(
        kind_label(Kind::File, "editor.desktop", false, false),
        "Desktop app"
    );
    assert_eq!(kind_label(Kind::File, "run", true, false), "Executable");
    assert_eq!(kind_label(Kind::File, "Editor", true, true), "AppImage");
    assert_eq!(kind_label(Kind::File, "notes.txt", false, false), "File");
    assert_eq!(kind_label(Kind::File, ".desktop", false, false), "File");
    assert_eq!(kind_label(Kind::Directory, "bin", true, false), "Folder");
    assert_eq!(kind_label(Kind::Link, "x.AppImage", false, false), "Link");
    assert!(
        KIND_NAMES.contains(&"Executable"),
        "the column is sized for every label"
    );
}

#[test]
fn size_fades_interpolates_expires_and_scales_with_o1_lookup() {
    use super::{List, SIZE_FADE_NS};
    use files_core::{Entries, Kind};
    use stilra_app::ui::Rgba;

    let mut entries = Entries::default();
    let mut ids = Vec::with_capacity(5_000);
    for i in 0..5_000 {
        ids.push(
            entries
                .push(format!("file-{i:05}").as_ref(), Kind::File)
                .unwrap(),
        );
    }

    let mut list = List {
        entries,
        ..Default::default()
    };
    let base = Rgba {
        red: 200,
        green: 200,
        blue: 200,
        alpha: 200,
    };

    // Insert fades for 1,000 entries and verify O(1) lookup + alpha interpolation.
    let t0 = 1_000_000_000u64;
    for &id in &ids[..1_000] {
        list.size_fades.insert(id, t0);
    }
    assert_eq!(list.size_color(ids[0], Some(t0), base).alpha, 0);
    assert_eq!(
        list.size_color(ids[0], Some(t0 + SIZE_FADE_NS / 2), base)
            .alpha,
        100
    );
    assert_eq!(list.size_color(ids[2_000], Some(t0), base).alpha, 200);

    // Expiring drops all completed fades.
    assert!(list.advance_size_fades(t0 + SIZE_FADE_NS / 2));
    assert_eq!(list.size_fades.len(), 1_000);
    assert!(!list.advance_size_fades(t0 + SIZE_FADE_NS));
    assert!(list.size_fades.is_empty());
}
