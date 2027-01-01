#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt;

const A: &str = "1234abcdef";
const B: &str = "00000000ab";

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stilra-nick-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn set_get_reload_and_clear_round_trip_through_a_private_file() {
    let dir = dir("round");
    let file = dir.join("config/zerotier-nicknames");
    let mut nicknames = Nicknames::at(Some(file.clone()));
    assert_eq!(nicknames.get(A), None);
    assert!(nicknames.set(A, Some("  Mum's PC ")).unwrap());
    assert!(
        !nicknames.set(A, Some("Mum's PC")).unwrap(),
        "unchanged writes nothing"
    );
    assert_eq!(nicknames.get(A), Some("Mum's PC"));
    assert_eq!(
        nicknames.get("1234ABCDEF"),
        Some("Mum's PC"),
        "IDs are case-insensitive"
    );
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let reloaded = Nicknames::at(Some(file));
    assert_eq!(reloaded.get(A), Some("Mum's PC"));

    let mut nicknames = reloaded;
    assert!(nicknames.set(A, None).unwrap());
    assert_eq!(nicknames.get(A), None);
    assert!(
        !nicknames.set(A, Some("")).unwrap(),
        "clearing twice is a no-op"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn blank_clears_but_a_still_invalid_name_is_refused_and_the_old_one_stays() {
    let dir = dir("invalid");
    let mut nicknames = Nicknames::at(Some(dir.join("n")));
    nicknames.set(A, Some("Laptop")).unwrap();
    for blank in ["", "   "] {
        nicknames.set(A, Some("Laptop")).unwrap();
        assert!(nicknames.set(A, Some(blank)).unwrap(), "{blank:?}");
        assert_eq!(
            nicknames.get(A),
            None,
            "{blank:?} restores the discovered name"
        );
    }
    nicknames.set(A, Some("Laptop")).unwrap();
    for bad in ["a\u{202e}b", "line\nbreak", "tab\tname", &"n".repeat(49)] {
        let error = nicknames.set(A, Some(bad)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        assert_eq!(
            nicknames.get(A),
            Some("Laptop"),
            "{bad:?} must keep the previous name"
        );
    }
    assert!(nicknames.set("xyz", Some("Nope")).is_err());
    assert!(nicknames.set("1234abcdef00", Some("Nope")).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_concurrent_session_edit_is_merged_not_overwritten() {
    let dir = dir("merge");
    let file = dir.join("n");
    let mut first = Nicknames::at(Some(file.clone()));
    let mut second = Nicknames::at(Some(file.clone()));
    first.set(A, Some("One")).unwrap();
    second.set(B, Some("Two")).unwrap();
    let merged = Nicknames::at(Some(file));
    assert_eq!((merged.get(A), merged.get(B)), (Some("One"), Some("Two")));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_hand_edited_file_is_read_leniently_and_hostile_lines_are_dropped() {
    let dir = dir("lenient");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("n");
    let long = "x".repeat(200);
    fs::write(
        &file,
        format!(
            "# comment\n\nnot a line\n{A}\tMum\n{B}\tbad\u{202e}name\nzzzzzzzzzz\tNo\n{A}\tMum v2\n1111111111\t{long}\n2222222222 spaces\n3333333333\t\n"
        ),
    )
    .unwrap();
    let nicknames = Nicknames::at(Some(file));
    assert_eq!(nicknames.get(A), Some("Mum v2"), "last duplicate wins");
    assert_eq!(nicknames.get(B), None);
    assert_eq!(nicknames.get("1111111111"), None);
    assert_eq!(nicknames.get("3333333333"), None);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_oversized_and_binary_files_mean_no_nicknames() {
    let dir = dir("bad");
    fs::create_dir_all(&dir).unwrap();
    assert_eq!(Nicknames::at(Some(dir.join("absent"))).names.len(), 0);
    assert_eq!(Nicknames::at(None).names.len(), 0);
    let big = dir.join("big");
    fs::write(&big, format!("{A}\tx\n").repeat(LIMIT as usize / 4)).unwrap();
    assert_eq!(Nicknames::at(Some(big)).names.len(), 0);
    let binary = dir.join("bin");
    fs::write(&binary, [0xff, 0xfe, b'\t', 0]).unwrap();
    assert_eq!(Nicknames::at(Some(binary)).names.len(), 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn saving_without_a_location_fails_and_leaves_memory_unchanged() {
    let mut nicknames = Nicknames::at(None);
    assert!(nicknames.set(A, Some("Name")).is_err());
    assert_eq!(nicknames.get(A), None);
}

#[test]
fn the_entry_cap_refuses_new_nicknames_but_allows_edits() {
    let dir = dir("cap");
    let file = dir.join("n");
    let mut nicknames = Nicknames::at(Some(file));
    for n in 0..MAX_ENTRIES {
        nicknames.names.insert(format!("{n:010x}"), "x".into());
    }
    nicknames.save().unwrap();
    assert!(nicknames.set("ffffffffff", Some("new")).is_err());
    assert!(nicknames.set("0000000000", Some("edited")).unwrap());
    assert_eq!(nicknames.get("0000000000"), Some("edited"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_file_that_cannot_be_read_is_never_overwritten() {
    let dir = dir("unreadable");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("n");
    let hand_edited = format!("{B}\tB\u{fc}ro\n").into_bytes();
    let mut latin1 = hand_edited;
    latin1.retain(|byte| *byte != 0xc3);
    fs::write(&file, &latin1).unwrap();
    let mut nicknames = Nicknames::at(Some(file.clone()));
    assert!(nicknames.set(A, Some("Mum")).is_err());
    assert_eq!(fs::read(&file).unwrap(), latin1, "the other names survive");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_full_file_of_the_longest_names_reads_back() {
    let dir = dir("full");
    let file = dir.join("n");
    let mut nicknames = Nicknames::at(Some(file.clone()));
    let longest = "\u{10348}".repeat(crate::MAX_CHARS);
    for n in 0..MAX_ENTRIES {
        nicknames.names.insert(format!("{n:010x}"), longest.clone());
    }
    nicknames.save().unwrap();
    assert_eq!(Nicknames::at(Some(file)).names.len(), MAX_ENTRIES);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn oversized_map_edits_leave_the_file_intact() {
    let dir = dir("overflow");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("n");
    let mut names = String::new();
    for n in 0..=MAX_ENTRIES {
        writeln!(names, "{n:010x}\tx").unwrap();
    }
    fs::write(&file, &names).unwrap();
    let mut loaded = Nicknames::at(Some(file.clone()));
    assert!(loaded.set("0000000000", Some("edit")).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), names);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn simultaneous_writers_merge_from_the_last_published_file() {
    let dir = dir("parallel");
    let file = dir.join("n");
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for index in 0..8 {
            let mut session = Nicknames::at(Some(file.clone()));
            let barrier = &start;
            scope.spawn(move || {
                barrier.wait();
                session.set(&format!("{index:010x}"), Some("desk")).unwrap();
            });
        }
    });
    assert_eq!(Nicknames::at(Some(file)).names.len(), 8);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn restoring_a_name_after_a_remote_clear_writes_it_back() {
    let dir = dir("restore");
    let file = dir.join("n");
    let mut local = Nicknames::at(Some(file.clone()));
    local.set(A, Some("desk")).unwrap();
    Nicknames::at(Some(file.clone())).set(A, None).unwrap();
    local.set(A, Some("desk")).unwrap();
    assert_eq!(Nicknames::at(Some(file)).get(A), Some("desk"));
    fs::remove_dir_all(dir).unwrap();
}
