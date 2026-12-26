use super::cache::{base_name, version};
use super::json_out::{dumps, num, obj, pretty, text};
use super::refs::reference_output;
use crate::common::json::Json;

fn field<'a>(record: &'a [(String, Json)], key: &str) -> &'a Json {
    &record.iter().find(|(k, _)| k == key).expect("field").1
}

#[test]
fn versions_compare_like_tuples() {
    assert_eq!(version("nix (Nix) 2.33.1").unwrap(), vec![2, 33, 1]);
    assert_eq!(version("3.37.2 2022-01-06").unwrap(), vec![3, 37, 2]);
    assert!(version("2.33").unwrap() < version("2.33.1").unwrap());
    assert!(version("nix 2.9").unwrap() < vec![2, 33]);
    assert!(version("no digits 7").is_err());
}

#[test]
fn json_matches_python_dumps() {
    let value = obj(vec![
        ("a", num(1.0)),
        ("b", Json::Arr(vec![num(2.0), text("x\"é\n")])),
        ("c", Json::Obj(vec![])),
        ("d", Json::Bool(true)),
    ]);
    assert_eq!(
        dumps(&value),
        r#"{"a": 1, "b": [2, "x\"\u00e9\n"], "c": {}, "d": true}"#
    );
    assert_eq!(
        pretty(&value),
        "{\n  \"a\": 1,\n  \"b\": [\n    2,\n    \"x\\\"\\u00e9\\n\"\n  ],\n  \"c\": {},\n  \"d\": true\n}"
    );
}

#[test]
fn store_names_are_final_components() {
    assert_eq!(
        base_name("/nix/store/abc-rust-minimal-1.0"),
        "abc-rust-minimal-1.0"
    );
    assert_eq!(base_name("abc-x"), "abc-x");
}

#[test]
fn reference_output_reports_each_ending() {
    let done = reference_output("sh", &["-c", "printf out; printf err >&2"], 10.0, 100);
    assert_eq!(field(&done, "status").as_str(), Some("complete"));
    assert_eq!(field(&done, "stdout").as_str(), Some("out"));
    assert_eq!(field(&done, "stderr").as_str(), Some("err"));
    assert_eq!(field(&done, "output_bytes").as_f64(), Some(6.0));

    let failed = reference_output("sh", &["-c", "exit 3"], 10.0, 100);
    assert_eq!(field(&failed, "status").as_str(), Some("failed"));
    assert_eq!(field(&failed, "exit_code").as_f64(), Some(3.0));

    let big = reference_output("sh", &["-c", "yes | head -c 5000"], 10.0, 100);
    assert_eq!(field(&big, "status").as_str(), Some("output-truncated"));
    assert_eq!(field(&big, "output_bytes").as_f64(), Some(100.0));

    let slow = reference_output("sh", &["-c", "sleep 5"], 0.2, 100);
    assert_eq!(field(&slow, "status").as_str(), Some("timeout"));

    let missing = reference_output("/nonexistent-program", &[], 1.0, 100);
    assert_eq!(field(&missing, "status").as_str(), Some("incomplete"));
    assert!(missing.iter().any(|(k, _)| k == "error"));
}

#[test]
fn continuous_output_and_inherited_streams_respect_the_reference_budget() {
    let big = reference_output("sh", &["-c", "yes x & yes y >&2 & wait"], 1.0, 65_536);
    assert_eq!(field(&big, "status").as_str(), Some("output-truncated"));
    assert_eq!(field(&big, "output_bytes").as_f64(), Some(65_536.0));
    let before = std::time::Instant::now();
    let inherited = reference_output("sh", &["-c", "sleep 5 & echo $!; exit 0"], 0.1, 1000);
    assert_eq!(field(&inherited, "status").as_str(), Some("timeout"));
    assert!(before.elapsed() < std::time::Duration::from_secs(2));
    let stdout = field(&inherited, "stdout");
    let pid = stdout.as_str().unwrap().trim().parse::<u32>().unwrap();
    let stat = format!("/proc/{pid}/stat");
    loop {
        match std::fs::read_to_string(&stat) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Ok(line) if line.rsplit_once(") Z ").is_some() => break,
            result => assert!(
                before.elapsed() < std::time::Duration::from_secs(2),
                "descendant is still running: {result:?}"
            ),
        }

        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
