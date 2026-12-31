use super::*;

const TEXT: &str = "fn f() {\n    // opt-switch: owner=ann since=2026-12-01\n    if stilra_sys::opt!(\"fast\") {}\n    if opt!(\"bare\") {}\n}\n";

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn dates_and_tags() {
    assert_eq!(days("1970-01-02"), Some(1));
    assert_eq!(days("2026-12-16"), Some(20_803));
    let sites = scan("a.rs", TEXT);
    assert_eq!(sites.len(), 2);
    assert_eq!(
        sites[0].tag,
        Some(Tag {
            owner: "ann".into(),
            since: days("2026-12-01").unwrap(),
            lifetime: Lifetime::Standard,
        })
    );
    assert_eq!(sites[1].tag, None);
}

#[test]
fn expiry_after_fourteen_days() {
    let sites = scan("a.rs", TEXT);
    let all = names(&["fast", "bare"]);
    let since = days("2026-12-01").unwrap();
    assert!(problems(&sites[..1], &names(&["fast"]), since + 14).is_empty());
    let old = problems(&sites[..1], &names(&["fast"]), since + 15);
    assert!(old[0].starts_with("a.rs:3 opt-switch-expired:"));
    assert!(old[0].contains("Fix: remove the old branch"));
    assert!(problems(&sites[1..], &all, since)[0].contains("opt-switch-untagged"));
}

#[test]
fn hw_only_and_untested_tags_exempt_expiry_and_reject_invalid_tokens() {
    let text = concat!(
        "fn f() {\n",
        "    // opt-switch: owner=lead since=2026-12-17 hw-only\n",
        "    if opt!(\"gpu-only\") {}\n",
        "    // opt-switch: owner=lead since=2026-12-17 untested\n",
        "    if opt!(\"needs-hw\") {}\n",
        "    // opt-switch: owner=lead since=2026-12-17 bogus\n",
        "    if opt!(\"bad-tok\") {}\n",
        "    // opt-switch: owner=lead since=2026-12-17 hw-only untested\n",
        "    if opt!(\"dup-tok\") {}\n",
        "}\n",
    );
    let sites = scan("a.rs", text);
    let since = days("2026-12-17").unwrap();
    let all = names(&["gpu-only", "needs-hw", "bad-tok", "dup-tok"]);
    assert!(problems(&sites[..2], &names(&["gpu-only", "needs-hw"]), since + 60).is_empty());
    assert!(list_line(&sites[0], since + 20).ends_with("\t20d\t[hw-only]"));
    assert!(list_line(&sites[1], since + 20).ends_with("\t20d\t[untested]"));
    let bad = problems(&sites[2..], &all, since);
    assert_eq!(
        bad.iter()
            .filter(|f| f.contains("opt-switch-untagged"))
            .count(),
        2
    );
}

#[test]
fn unknown_unused_and_all_problems_at_once() {
    let text = "fn f() {\n    let a = opt!(\"tpyo\");\n    opt_active!(\"fast\");\n}\n";
    let sites = scan("a.rs", text);
    let found = problems(&sites, &names(&["fast", "idle"]), 0);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().any(|f| f.contains("opt-switch-unknown")));
    assert!(found.iter().any(|f| f.contains("opt-switch-untagged")));
    assert!(found.iter().any(|f| f.contains("opt-switch-unused")));
}

#[test]
fn active_and_test_sites_need_no_tag() {
    let text = "fn f() { opt_active!(\"fast\"); }\n#[cfg(test)]\nmod tests {\n    fn t() { opt!(\"fast\"); }\n    fn u() { with_opt(\"fast\", true, || ()); }\n}\n";
    let sites = scan("a.rs", text);
    assert_eq!(sites.len(), 3);
    assert!(problems(&sites, &names(&["fast"]), 0).is_empty());
    let in_tests_file = scan("x/a_tests.rs", "fn t() { opt!(\"fast\"); }\n");
    assert!(problems(&in_tests_file, &names(&["fast"]), 0).is_empty());
}

#[test]
fn registry_lines_are_parsed() {
    let text = "pub const KNOWN: &[&str] = &[\n    \"a\",\n    \"b-c\",\n];\nfn x() { \"z\", }";
    assert_eq!(registry_names(text), ["a", "b-c"]);
}
