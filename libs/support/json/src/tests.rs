//! Python parity of the JSON layer: `repr(float)` and `json.dumps` layouts are the report text.

use super::{Style, dumps, parse, repr_f64};

#[test]
fn float_repr_matches_python() {
    for (number, python) in [
        (1.0, "1.0"),
        (0.1, "0.1"),
        (1e16, "1e+16"),
        (1234567890123456.0, "1234567890123456.0"),
        (1e-5, "1e-05"),
        (0.0001, "0.0001"),
        (-2.5e-7, "-2.5e-07"),
        (123.456, "123.456"),
        (1.5e300, "1.5e+300"),
        (10000000.123, "10000000.123"),
        (-0.0, "-0.0"),
    ] {
        assert_eq!(repr_f64(number), python, "{number:e}");
    }
}

#[test]
fn dumps_matches_python_layouts() {
    let value = parse(
        br#"{"a": [1, 2.0, {"b": null}], "c": {}, "d": [], "e": "\u00e9\ud83d\ude00\u007f"}"#,
    )
    .unwrap();

    assert_eq!(
        dumps(&value, Style::Compact),
        r#"{"a":[1,2.0,{"b":null}],"c":{},"d":[],"e":"\u00e9\ud83d\ude00\u007f"}"#
    );
    assert_eq!(
        dumps(&value, Style::Spaced),
        r#"{"a": [1, 2.0, {"b": null}], "c": {}, "d": [], "e": "\u00e9\ud83d\ude00\u007f"}"#
    );
    assert_eq!(
        dumps(&value, Style::Indent),
        "{\n  \"a\": [\n    1,\n    2.0,\n    {\n      \"b\": null\n    }\n  ],\
         \n  \"c\": {},\n  \"d\": [],\n  \"e\": \"\\u00e9\\ud83d\\ude00\\u007f\"\n}"
    );
}

#[test]
fn duplicate_keys_keep_first_position_and_last_value() {
    let value = parse(br#"{"a": 1, "b": 2, "a": 3}"#).unwrap();

    assert_eq!(dumps(&value, Style::Compact), r#"{"a":3,"b":2}"#);
}

#[test]
fn deeply_nested_json_is_rejected_without_stack_overflow() {
    let deep_list = format!("{}{}", "[".repeat(512), "]".repeat(512));
    assert!(parse(deep_list.as_bytes()).is_err());

    let deep_object = format!(
        "{}{}",
        "{\"a\":".repeat(512),
        "1".to_owned() + &"}".repeat(512)
    );
    assert!(parse(deep_object.as_bytes()).is_err());
}
