use super::parse;
use crate::json::Json;

fn json(text: &str) -> Json {
    crate::json::parse(text.as_bytes()).unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn toml(text: &str) -> Json {
    parse(text.as_bytes()).unwrap_or_else(|error| panic!("{text}: {error}"))
}

#[test]
fn tables_dotted_keys_and_arrays() {
    let text = "a = 1 # note\n[b]\nc.d = 'x'\n\"e f\" = [1, 0x1f, 0o7, 0b11, -2_000]\n\
                [[g]]\nh = true\n[[g]]\ni = { j = false, k.l = \"\\u00e9\\n\" }\n";
    let expected = r#"{"a": 1, "b": {"c": {"d": "x"}, "e f": [1, 31, 7, 3, -2000]},
                       "g": [{"h": true}, {"i": {"j": false, "k": {"l": "é\n"}}}]}"#;
    assert_eq!(toml(text), json(expected));
}

#[test]
fn multiline_strings_follow_tomllib() {
    let text = "a = \"\"\"\nx\\\n   y\"\"\"\nb = '''\nraw\\n'''\nc = \"\"\"q\"\"\"\"\"\n";
    assert_eq!(
        toml(text),
        json(r#"{"a": "xy", "b": "raw\\n", "c": "q\"\""}"#)
    );
}

#[test]
fn super_tables_may_follow_subtables() {
    assert_eq!(
        toml("[a.b]\nc = 1\n[a]\nd = 2\n"),
        json(r#"{"a": {"b": {"c": 1}, "d": 2}}"#)
    );
}

#[test]
fn invalid_or_unsupported_documents_fail_closed() {
    for text in [
        "a = 1\na = 2\n",
        "[a]\n[a]\n",
        "a = {b = 1}\n[a]\n",
        "a.b = 1\n[a]\n",
        "[a]\nb = 1\n[a.b]\n",
        "a = [1]\n[[a]]\n",
        "a = 1.5\n",
        "a = 1979-05-27\n",
        "a = inf\n",
        "a = 01\n",
        "a = 1 b = 2\n",
        "a = \"\\x\"\n",
        "a = { b = 1, }\n",
        "a = 9223372036854775808\n",
        "a = 'x\u{7f}'\n",
    ] {
        assert!(parse(text.as_bytes()).is_err(), "{text:?}");
    }
}

#[test]
fn repository_manifests_and_config_parse() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for name in [
        "Cargo.toml",
        "Cargo.lock",
        ".cargo/config.toml",
        "tools/dev/Cargo.toml",
        "tools/common/Cargo.toml",
    ] {
        let text = std::fs::read(root.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            parse(&text).is_ok_and(|value| value.is_obj()),
            "{name}: {:?}",
            parse(&text).err()
        );
    }
}
