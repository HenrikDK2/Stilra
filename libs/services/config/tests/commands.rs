//! Configured commands keep their own quoting rules and run without a shell.

use stilra_config::command_words;

#[test]
fn command_words_preserve_quoting_and_literal_text() {
    let cases: &[(&str, &[&str])] = &[
        (" \tfoot\n\u{2003}--version\r\n", &["foot", "--version"]),
        (
            r#"foot --title "Work files" "" "#,
            &["foot", "--title", "Work files", ""],
        ),
        (
            r#""/opt/Work files/tool" arg"#,
            &["/opt/Work files/tool", "arg"],
        ),
        (
            r#"foot pre" two words"post x""y"#,
            &["foot", "pre two wordspost", "xy"],
        ),
        (r#"foot \"quote\" \\"#, &["foot", "\"quote\"", "\\"]),
        (
            r#"foot "a \"quote\" and \\ path""#,
            &["foot", "a \"quote\" and \\ path"],
        ),
        (
            r#"foot "a\q\ space" plain\q a\ b"#,
            &["foot", r"a\q\ space", r"plain\q", "a\\", "b"],
        ),
        ("foot trailing\\", &["foot", "trailing\\"]),
        (
            r#"foot 'two words' $NAME *.txt | cat"#,
            &["foot", "'two", "words'", "$NAME", "*.txt", "|", "cat"],
        ),
        (r##"foot "# literal" #"##, &["foot", "# literal", "#"]),
        ("foot \"café\u{2003}notes\"", &["foot", "café\u{2003}notes"]),
    ];

    for &(source, expected) in cases {
        assert_eq!(command_words(source).unwrap(), expected, "{source:?}");
    }
}

#[test]
fn command_words_report_missing_programs_and_unclosed_quotes() {
    for (source, message) in [
        ("", "Enter a command name."),
        (" \t\r\n\u{2003}", "Enter a command name."),
        ("\"\"", "Enter a command name."),
        ("\"\" --flag", "Enter a command name."),
        ("\"\" \"\" ", "Enter a command name."),
        ("\"", "Close the double quote."),
        ("foot \"", "Close the double quote."),
        ("foot \"unfinished\\", "Close the double quote."),
        ("\"\" \"", "Close the double quote."),
        (r#"foot "unfinished\""#, "Close the double quote."),
    ] {
        assert_eq!(command_words(source), Err(message), "{source:?}");
    }
}
