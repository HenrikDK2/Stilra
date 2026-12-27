use super::*;

fn sample() -> Vec<Record> {
    vec![
        Record::new(0, "dir", &["folder 00"]),
        Record::new(12, "key", &["Super+Right"]),
        Record::new(40, "pointer", &["move", "100", "50%"]),
        Record::new(41, "empty", &[]),
    ]
}

#[test]
fn render_then_parse_round_trips_awkward_fields() {
    let text = render("input", &sample());
    assert!(text.starts_with("stilra-fixture 1 input\n"));
    assert!(text.contains("0 dir folder%2000\n"));
    assert_eq!(parse("input", &text), Ok(sample()));
}

#[test]
fn comments_and_blank_lines_are_skipped() {
    let text = "stilra-fixture 1 panel\n# note\n\n5 update a b\n";
    assert_eq!(
        parse("panel", text).unwrap(),
        vec![Record::new(5, "update", &["a", "b"])]
    );
}

#[test]
fn malformed_files_name_the_line() {
    for (text, line) in [
        ("", "line 1"),
        ("stilra-fixture 1 other\n", "line 1"),
        ("stilra-fixture 1 x\nsoon key a\n", "line 2"),
        ("stilra-fixture 1 x\n5\n", "line 2"),
        ("stilra-fixture 1 x\n1 k a\n2 k %zz\n", "line 3"),
        ("stilra-fixture 1 x\n1 k %4\n", "line 2"),
    ] {
        let error = parse("x", text).unwrap_err();
        assert!(error.starts_with(line), "{text:?}: {error}");
    }
}

#[test]
fn names_are_file_stems() {
    for good in ["commits", "files-tree", "a1"] {
        assert!(valid_name(good));
    }
    for bad in ["", "../x", "A", "a b", "a.fix", &"a".repeat(33)] {
        assert!(!valid_name(bad));
    }
}

#[test]
fn write_and_load_use_the_directory() {
    let dir = std::env::temp_dir().join(format!("stilra-fixtures-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    write(&dir, "commits", &sample()).unwrap();
    assert_eq!(load_from(&dir, "commits").unwrap(), sample());
    assert!(load_from(&dir, "missing").is_err());
    assert!(write(&dir, "../x", &[]).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn empty_fields_round_trip_but_empty_kind_preserves_old_stream() {
    let dir = env::temp_dir().join(format!("stilra-kind-{}", std::process::id()));
    let records = [Record::new(1, "key", &["", ""])];
    write(&dir, "input", &records).unwrap();
    assert!(write(&dir, "input", &[Record::new(1, "", &["key"])]).is_err());
    assert_eq!(load_from(&dir, "input").unwrap(), records);
    fs::remove_dir_all(dir).unwrap();
}
