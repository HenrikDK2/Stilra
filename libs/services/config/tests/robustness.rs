//! Damaged configuration text never panics the lexer or value parsers.

use stilra_config::{
    Alpha, Color, DurationError, Units, block_header, block_settings, command_words, first_word,
    parse_nanos, uncomment, uncomment_color_value,
};

use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const SAMPLE: &str = r##"# comment
output "DP-1" {
    peak = 800 # nits
    color = #336699cc
    interval = 1.5s
}
bind = Mod+Return exec "foot --title 'a b'"
"##;

#[test]
fn lexer_and_value_parsers_survive_damaged_text() {
    robustness("config", &[SAMPLE.as_bytes()], |bytes| {
        let text = String::from_utf8_lossy(bytes);

        for line in text.lines() {
            let _ = (
                uncomment(line),
                uncomment_color_value(line),
                first_word(line),
            );
            let _ = block_header(line);
            let _ = Color::parse(line, Alpha::Optional);
            let _ = parse_nanos(line, Units::LONG);
        }

        for _ in block_settings(&text, "output") {}
    });
}

#[test]
fn duration_rejects_malformed_and_overflowing_counts() {
    let largest = u64::MAX / 1_000_000;
    assert_eq!(
        parse_nanos(&format!("{largest}ms"), Units::LONG),
        Ok(largest * 1_000_000)
    );
    assert_eq!(parse_nanos("0ms", Units::LONG), Ok(0));
    assert_eq!(
        parse_nanos("", Units::LONG),
        Err(DurationError::MissingUnit)
    );

    for text in ["ms", "-1ms", "1.5ms", "１ms", "18446744073709551616ms"] {
        assert_eq!(parse_nanos(text, Units::LONG), Err(DurationError::Invalid));
    }

    assert_eq!(
        parse_nanos(&format!("{}ms", largest + 1), Units::LONG),
        Err(DurationError::Invalid)
    );
}

#[test]
fn command_lexer_handles_empty_quotes_and_truncated_escapes() {
    assert!(command_words("").is_err());
    assert_eq!(
        command_words(r#"foot "" "café #2""#).unwrap(),
        ["foot", "", "café #2"]
    );
    assert_eq!(command_words("foot \\").unwrap(), ["foot", "\\"]);

    for text in ["foot \"", "foot \"unfinished\\"] {
        assert!(command_words(text).is_err(), "{text:?}");
    }
}
