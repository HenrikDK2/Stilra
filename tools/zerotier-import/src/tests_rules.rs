//! Text and JSON rules shared with the Python implementation this tool replaced.

use crate::json::Json;
use crate::tests::{DEVICE, NETWORK, shot};

#[test]
fn names_follow_python_rules() {
    let name = |value: &str| {
        let row = format!(
            r#"[{{"nwid":"{NETWORK}","authorized":true,"address":"{DEVICE}","name":{value}}}]"#
        );

        String::from_utf8(shot(&row, "controller").unwrap())
            .unwrap()
            .contains("\"name\"")
    };

    assert!(name(r#""  Desk  ""#));
    assert!(!name(r#""   ""#));
    assert!(!name(r#""a\u0001""#));
    assert!(!name(r#""a\ud800""#));
    assert!(!name("5"));
}

#[test]
fn strict_json_matches_python_loader() {
    for text in [
        "[1,]",
        "{'a':1}",
        "[01]",
        "[1.]",
        "\"\t\"",
        "[1] x",
        "[\"\\x\"]",
        "",
        "[1e]",
    ] {
        assert!(Json::parse(text.as_bytes()).is_err(), "{text:?}");
    }

    assert!(Json::parse(b"[NaN, Infinity, -Infinity, -0, 1E+2]").is_ok());
    assert_eq!(
        Json::parse(br#"{"a":1,"a":2}"#).unwrap().get("a"),
        Some(&Json::Int(2))
    );
    assert!(Json::parse(&b"[".repeat(2000)).is_err());
}
