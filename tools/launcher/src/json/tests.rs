use super::*;

fn parsed(text: &str) -> Json {
    parse(text.as_bytes()).unwrap_or_else(|error| panic!("{text}: {error}"))
}

#[test]
fn encode_matches_python_dumps() {
    let value = parsed(r#"{"b": 1, "a": ["é\u0000", null, true, -2], "Z": {}}"#);
    assert_eq!(
        encode(&value, true),
        br#"{"Z":{},"a":["\u00e9\u0000",null,true,-2],"b":1}"#
    );
    assert_eq!(
        encode(&value, false),
        br#"{"b":1,"a":["\u00e9\u0000",null,true,-2],"Z":{}}"#
    );
    assert_eq!(
        encode(&Json::str("😀\t\"\\"), true),
        br#""\ud83d\ude00\t\"\\""#
    );
}

#[test]
fn surrogateescape_round_trips_invalid_bytes() {
    let raw = Json::str(b"a\xffb");
    assert_eq!(encode(&raw, true), br#""a\udcffb""#);
    assert_eq!(parse(br#""a\udcffb""#), Ok(raw));
    assert!(parse(br#""\ud800""#).is_err());
    assert_eq!(parsed(r#""\ud83d\ude00""#), Json::str("😀"));
}

#[test]
fn objects_compare_like_dicts() {
    assert_eq!(
        parsed(r#"{"a": 1, "b": [2]}"#),
        parsed(r#"{"b": [2], "a": 1}"#)
    );
    assert_ne!(parsed(r#"{"a": 1}"#), parsed(r#"{"a": 1, "b": 2}"#));
    assert_ne!(parsed("[1, 2]"), parsed("[2, 1]"));
    assert_eq!(parsed(r#"{"a": 1, "a": 2}"#), parsed(r#"{"a": 2}"#));
}

#[test]
fn strict_parse_rejects_malformed_documents() {
    for text in ["", "[1,]", "{\"a\" 1}", "01", "[1] x", "\"\t\"", "tru"] {
        assert!(parse(text.as_bytes()).is_err(), "{text}");
    }
    assert!(parse(b"\"\xff\"").is_err());
    assert_eq!(
        parsed("12345678901234567890"),
        Json::Int(12_345_678_901_234_567_890)
    );
}

#[test]
fn sorting_follows_code_points() {
    let mut names = vec![
        "é".as_bytes().to_vec(),
        b"a".to_vec(),
        b"Z".to_vec(),
        b"\xff".to_vec(),
    ];
    py_sort(&mut names);
    assert_eq!(
        names,
        [
            b"Z".to_vec(),
            b"a".to_vec(),
            "é".as_bytes().to_vec(),
            b"\xff".to_vec()
        ]
    );
}

#[test]
fn truthiness_matches_python() {
    for (text, truth) in [
        ("0", false),
        ("[]", false),
        ("{}", false),
        ("\"\"", false),
        ("null", false),
        ("0.0", false),
    ] {
        assert_eq!(parsed(text).truthy(), truth, "{text}");
    }
    assert!(parsed("[0]").truthy());
}
