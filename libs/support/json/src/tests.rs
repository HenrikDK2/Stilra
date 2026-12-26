//! Python parity of the JSON layer: `repr(float)` and `json.dumps` layouts are the report text.

use super::{Style, Value, dumps, parse, parse_split, quote, repr_f64};
use std::fmt::Write as _;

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

fn rejected(text: &str) -> &'static str {
    parse(text.as_bytes()).expect_err(text).what
}

#[test]
fn duplicate_keys_keep_the_last_value_in_large_objects_too() {
    let mut text = String::from("{");
    for index in 0..100 {
        let _ = write!(text, "\"k{index}\": {index}, ");
    }
    text += "\"k3\": \"last\", \"k99\": 0, \"k99\": 1}";
    let value = parse(text.as_bytes()).unwrap();
    let dict = value.as_dict().unwrap();

    assert_eq!(dict.len(), 100);
    assert_eq!(dict.get("k3"), Some(&"last".into()));
    assert_eq!(dict.get("k99"), Some(&1.into()));
    assert_eq!(dict.iter().nth(3).unwrap().0.as_str(), "k3");
}

#[test]
fn a_repeated_split_member_is_rejected() {
    assert!(parse_split(br#"{"e": [1], "e": [2]}"#, "e").is_err());
}

#[test]
fn unpaired_surrogate_escapes_are_rejected() {
    for text in [
        r#""\ud800""#,
        r#""\udc00""#,
        r#""\ud800\u0041""#,
        r#""\ud800x""#,
    ] {
        assert_eq!(rejected(text), "unpaired surrogate", "{text}");
    }

    assert_eq!(parse(br#""\ud83d\ude00""#).unwrap(), "\u{1f600}".into());
}

#[test]
fn raw_control_characters_and_invalid_utf8_are_rejected() {
    assert_eq!(rejected("\"a\tb\""), "control character in string");
    assert!(parse(b"\"\xff\"").is_err());
    assert!(parse(b"{\"\xc3\": 1}").is_err());
}

#[test]
fn numbers_follow_the_json_grammar_within_limits() {
    for text in [
        "01", "-", "1.", ".5", "-.5", "1e", "1e+", "+1", "--1", "1-2", "0x10",
    ] {
        assert!(parse(text.as_bytes()).is_err(), "{text}");
    }

    assert!(parse(b"-0").is_ok());
    assert!(parse(b"[1e5, 1E-2, -0.5e+3]").is_ok());
    let long = "1".repeat(1000);
    assert_eq!(rejected(&long), "number too long");
    assert_eq!(rejected(&format!("0.{long}")), "number too long");
    assert_eq!(
        rejected("170141183460469231731687303715884105728"),
        "integer out of range"
    );
    assert!(parse(b"170141183460469231731687303715884105727").is_ok());
    assert!(parse(b"1e999").is_ok());
}

#[test]
fn nesting_up_to_the_depth_limit_parses() {
    let at_limit = format!(
        "{}{}",
        "[".repeat(super::MAX_DEPTH),
        "]".repeat(super::MAX_DEPTH)
    );
    assert!(parse(at_limit.as_bytes()).is_ok());

    let over = format!(
        "{}{}",
        "[".repeat(super::MAX_DEPTH + 1),
        "]".repeat(super::MAX_DEPTH + 1)
    );
    assert_eq!(rejected(&over), "nesting too deep");
}

#[test]
fn path_walks_keys_and_list_indexes() {
    let json = parse(br#"{"a":{"b":[1,{"c":"x"}]},"e":[],"n":-2.5e1}"#).unwrap();

    assert_eq!(json.path("a.b.0").as_f64(), Some(1.0));
    assert_eq!(json.path("a.b.1.c").as_str(), Some("x"));
    assert_eq!(json.path("n").as_f64(), Some(-25.0));
    assert!(!json.path("e").truthy() && !json.path("missing.deeper").truthy());
    assert_eq!(json.path("a.b.9"), &Value::Null);
    assert_eq!(json.path("a.b.x"), &Value::Null);
}

#[test]
fn quote_escapes_quotes_controls_and_non_ascii() {
    assert_eq!(quote("a\"b\\c\n\u{1}"), r#""a\"b\\c\n\u0001""#);
    assert_eq!(quote("\u{e9}"), r#""\u00e9""#);
}

#[test]
fn split_member_is_unique_in_both_orders() {
    for text in [
        r#"{"e":1,"e":[]}"#,
        r#"{"e":[],"e":1}"#,
        r#"{"e":1,"\u0065":2}"#,
        r#"{"e":[1,]}"#,
    ] {
        assert!(parse_split(text.as_bytes(), "e").is_err(), "{text}");
    }

    let (meta, ranges) = parse_split(br#"{"e":[1]}"#, "e").unwrap();
    assert!(!meta.has("e"));
    assert_eq!(ranges.unwrap().len(), 1);
    assert!(super::parse_range(b"1", 0..usize::MAX).is_err());
}

#[test]
fn mixed_timestamps_have_exact_transitive_order() {
    use super::num::cmp;
    let limit = -(i64::MIN as f64);
    assert_eq!(Value::Float(limit).as_i64(), None);
    assert_eq!(Value::Float(-limit).as_i64(), Some(i64::MIN));
    assert_eq!(Value::Float(limit).as_i128(), Some(1_i128 << 63));
    let series = [
        Value::Float(f64::NEG_INFINITY),
        Value::Int(-1),
        Value::Float(-0.5),
        Value::Int(0),
        Value::Float((1_i64 << 53) as f64),
        Value::Int((1_i64 << 53) + 1),
        Value::Int(i64::MAX),
        Value::Float(limit),
        Value::Big(i128::MAX),
        Value::Float(-(i128::MIN as f64)),
        Value::Float(f64::INFINITY),
        Value::Float(f64::NAN),
    ];
    for (i, a) in series.iter().enumerate() {
        for (j, b) in series.iter().enumerate() {
            assert_eq!(cmp(a, b), i.cmp(&j), "{a:?} {b:?}");
        }
    }
}
