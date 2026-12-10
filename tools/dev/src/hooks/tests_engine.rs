//! The regex and shell-split engines the guards stand on, plus the Python write scanner.

use super::digest_shape::{cents, clip_text, quoted};
use super::pyscan::writes_file;
use crate::common::json::Json;
use crate::common::regex::Regex;
use crate::common::shlex;

fn find(pattern: &str, flags: &str, text: &str) -> Option<String> {
    let found = Regex::new(pattern, flags).search(text)?;

    Some(text[found.start()..found.end()].to_string())
}

#[test]
fn regex_matches_like_python() {
    assert_eq!(find(r"a+?b", "", "aaab"), Some("aaab".into()));
    assert_eq!(find(r"a*?b", "", "aaab"), Some("aaab".into()));
    assert_eq!(find(r"\bgit\b", "", "digit git"), Some("git".into()));
    assert_eq!(find(r"(\w)\1", "", "abccd"), Some("cc".into()));
    assert_eq!(find(r"foo(?!bar)", "", "foobar foobaz"), Some("foo".into()));
    assert_eq!(find(r"^b$", "m", "a\nb\nc"), Some("b".into()));
    assert_eq!(find(r"^b$", "", "a\nb\nc"), None);
    assert_eq!(find(r"a.b", "", "a\nb"), None);
    assert_eq!(find(r"a.b", "s", "a\nb"), Some("a\nb".into()));
    assert_eq!(find(r"(?i)QUEUED", "", "a queued"), Some("queued".into()));
    assert_eq!(find(r"x{2,3}", "", "xxxxx"), Some("xxx".into()));
    assert_eq!(find(r"[^\s<|&;>-][a-z]*", "", "-a b"), Some("a".into()));
    assert_eq!(find(r"a$", "", "a\n"), Some("a".into()));
    assert_eq!(find(r"é+", "", "caféé!"), Some("éé".into()));
}

#[test]
fn regex_full_match_backtracks_into_alternatives() {
    let bound = Regex::new(r"--since|--grep|--|.*\.\..*", "");

    for word in ["--", "--since", "a..b"] {
        assert!(bound.full_match(word), "{word}");
    }

    for word in ["--sincex", "-", "ab"] {
        assert!(!bound.full_match(word), "{word}");
    }

    assert!(Regex::new(r"a|ab", "").full_match("ab"));
}

#[test]
fn regex_find_all_and_sub_skip_empty_matches_like_finditer() {
    let digits = Regex::new(r"\d*", "");
    assert_eq!(digits.find_all("a12").len(), 3);
    let sub = Regex::new(r"(\d)", "").sub("a1b2", |m| format!("<{}>", m.group("a1b2", 1).unwrap()));
    assert_eq!(sub, "a<1>b<2>");
}

#[test]
fn shlex_splits_and_quotes_like_python() {
    let split = |text: &str| shlex::split(text, true);
    assert_eq!(
        split("-C 'a b' log \"x y\" z\\ w"),
        Some(vec![
            "-C".into(),
            "a b".into(),
            "log".into(),
            "x y".into(),
            "z w".into()
        ])
    );
    assert_eq!(split("a # comment b"), Some(vec!["a".into()]));
    assert_eq!(split("a#b c"), Some(vec!["a".into()]));
    assert_eq!(
        shlex::split("a#b c", false),
        Some(vec!["a#b".into(), "c".into()])
    );
    assert_eq!(split("'open"), None);
    assert_eq!(split("trailing\\"), None);
    assert_eq!(split("\"a\\$b\""), Some(vec!["a\\$b".into()]));
    assert_eq!(shlex::quote("it's"), "'it'\"'\"'s'");
    assert_eq!(shlex::quote("safe-1.rs"), "safe-1.rs");
    assert_eq!(shlex::quote(""), "''");
}

#[test]
fn python_write_scan_reads_calls_not_strings() {
    for body in [
        "Path('x').write_text('y')",
        "p.write_bytes(b'')",
        "open('x', 'w').write('1')",
        "open('x', mode='a')",
        "f = open(path, 'x')",
        "with open(p, \"w\") as f:\n    f.write('a')",
    ] {
        assert!(writes_file(body), "{body}");
    }

    for body in [
        "print(\"open(p, 'w')\")",
        "open('x')",
        "open('x', 'r')",
        "open('x', 'rb')",
        "# open('x', 'w')\nprint(1)",
        "def write_text(self): pass",
        "print(f'{x}')",
    ] {
        assert!(!writes_file(body), "{body}");
    }

    assert!(
        writes_file("open('x', 'w'\nunterminated 'string"),
        "falls back to the pattern"
    );
}

#[test]
fn digest_text_helpers_match_python_formatting() {
    assert_eq!(quoted("é\"\n"), "\"\\u00e9\\\"\\n\"");
    assert_eq!(quoted("😀"), "\"\\ud83d\\ude00\"");
    assert_eq!(cents(&Json::Num(1.23456)), Json::Str("1.23".into()));
    assert_eq!(cents(&Json::Num(3.0)), Json::Str("3.0".into()));
    assert_eq!(cents(&Json::Num(0.5)), Json::Str("0.5".into()));
    assert_eq!(cents(&Json::Num(0.125)), Json::Str("0.12".into()));
    assert_eq!(clip_text("a  b\n c", 160), "a b c");
    assert_eq!(clip_text(&"x".repeat(200), 160).chars().count(), 160);
    assert!(clip_text(&"x".repeat(200), 160).ends_with('…'));
    assert_eq!(
        clip_text(&format!("a  {}", "b".repeat(10)), 600),
        format!("a  {}", "b".repeat(10))
    );
}
