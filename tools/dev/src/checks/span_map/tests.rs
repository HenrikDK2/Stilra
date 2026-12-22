use super::*;

const TABLE: &str = r#"
//! Rows ("not", "one").
pub(super) const HEAD: &[Span] = &[
    ("frame", "cpu", "render", &[("wm/frame.rs", "draw")]),
    (
        "commit", // ("nor", "this")
        "wait",
        "client",
        &[("wm/commit.rs", "commit"), ("wm/shm.rs", "copy")],
    ),
];
"#;

fn files(file: &str) -> Option<String> {
    match file {
        "wm/frame.rs" => Some("pub(crate) fn draw() {}".into()),
        "wm/commit.rs" => Some("fn commit_all() {}\n// fn of commit".into()),
        _ => None,
    }
}

#[test]
fn rows_are_read_with_all_their_entries() {
    let spans = spans(TABLE).unwrap();
    let names: Vec<&str> = spans.iter().map(|span| span.name.as_str()).collect();
    assert_eq!(names, ["frame", "commit"]);
    assert_eq!(spans[1].entries[1], ("wm/shm.rs".into(), "copy".into()));

    for broken in ["", "((\"a\"))", "(\"a\", \"b\", \"c\", &[(\"f\")])"] {
        assert!(super::spans(broken).is_err(), "{broken}");
    }
}

#[test]
fn moved_functions_and_missing_files_are_named() {
    let spans = spans(TABLE).unwrap();
    let sources = ["span!(\"frame\")".to_owned()];
    assert!(span_problems(&spans[0], files, &sources).is_empty());
    assert_eq!(
        span_problems(&spans[1], files, &sources),
        [
            "wm/commit.rs has no function `commit`",
            "wm/shm.rs is missing",
            "no source emits it"
        ]
    );
}

#[test]
fn only_rows_of_the_span_section_are_documented() {
    let contract = "| `early` | x |\n# Span source map\n| Name | Kind |\n| `frame` | cpu |\n";
    assert_eq!(documented(contract), ["frame"].into());
}
