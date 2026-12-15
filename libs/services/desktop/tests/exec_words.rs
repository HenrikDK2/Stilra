//! Desktop Exec tokenization and expansion retain their distinct quote-validation policies.

use stilra_desktop::{DesktopEntry, exec_words};

#[test]
fn exec_words_preserve_quoting_escapes_and_literal_tokens() {
    let cases: &[(&str, &[&str])] = &[
        (" \ttool\n\u{2003}arg\r\n", &["tool", "arg"]),
        (r#"tool -s %s "a b" %i"#, &["tool", "-s", "%s", "a b", "%i"]),
        (
            r#""/opt/Work files/tool" arg"#,
            &["/opt/Work files/tool", "arg"],
        ),
        (
            r#"tool pre" two words"post x""y"#,
            &["tool", "pre two wordspost", "xy"],
        ),
        (
            r#"tool "a\q \"quote\" \\ path""#,
            &["tool", "aq \"quote\" \\ path"],
        ),
        (
            r#"tool plain\q a\ b \\"#,
            &["tool", r"plain\q", "a\\", "b", r"\\"],
        ),
        ("tool trailing\\", &["tool", "trailing\\"]),
        (
            r#"tool 'two words' $NAME *.txt | cat"#,
            &["tool", "'two", "words'", "$NAME", "*.txt", "|", "cat"],
        ),
        ("tool \"café\u{2003}notes\"", &["tool", "café\u{2003}notes"]),
        (r#""""#, &[""]),
        (r#""" --flag"#, &["", "--flag"]),
        (r#"tool "" """#, &["tool", "", ""]),
        ("\0 \"a\0b\"", &["\0", "a\0b"]),
    ];

    for &(source, expected) in cases {
        assert_eq!(exec_words(source).unwrap(), expected, "{source:?}");
    }
}

#[test]
fn exec_words_require_balanced_quotes_and_at_least_one_word() {
    for source in [
        "",
        " \t\r\n\u{2003}",
        "\"",
        "tool \"",
        "tool \"unfinished\\",
        r#"tool "unfinished\""#,
        r#"tool \"quoted\""#,
    ] {
        assert_eq!(exec_words(source), None, "{source:?}");
    }
}

#[test]
fn desktop_expansion_keeps_lenient_quoting_and_empty_arguments() {
    let cases: &[(&str, &[&str])] = &[
        ("tool \"unfinished", &["tool", "unfinished"]),
        ("tool \"unfinished\\", &["tool", "unfinished"]),
        (r#""""#, &[""]),
        (r#"tool "" %f"#, &["tool", ""]),
        ("tool \"a\0b\"", &["tool", "a\0b"]),
        (r#"tool "a\q" plain\q"#, &["tool", "aq", r"plain\q"]),
    ];

    for &(source, expected) in cases {
        let entry = DesktopEntry {
            exec: Some(source.into()),
            ..DesktopEntry::default()
        };
        assert_eq!(entry.command(&[]).unwrap(), expected, "{source:?}");
    }
}

#[test]
fn command_identity_uses_the_expanded_first_word_only() {
    for (exec, expected) in [
        (r#""/opt/Work files/tool" %f"#, Some("tool")),
        ("env NAME=value tool", Some("env")),
        ("tool --arg", Some("tool")),
        ("%f", None),
    ] {
        let entry = DesktopEntry {
            exec: Some(exec.into()),
            ..DesktopEntry::default()
        };
        assert_eq!(entry.command_basename().as_deref(), expected);
    }
}
