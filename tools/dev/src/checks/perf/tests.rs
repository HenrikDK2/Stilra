use super::rules;

fn ids(source: &str) -> Vec<&'static str> {
    rules(source).1.iter().map(|hit| hit.id).collect()
}

#[test]
fn stable_sort_of_primitives_is_flagged() {
    let source = "fn f() {\n    let mut names: Vec<String> = load();\n    names.sort();\n    let mut t: Vec<f64> = load();\n    t.sort_by(|a, b| a.total_cmp(b));\n}\n";
    assert_eq!(ids(source), ["perf-sort-stable", "perf-sort-stable"]);
}

#[test]
fn stable_sort_of_records_or_marked_sorts_pass() {
    let source = "fn f() {\n    let mut rows: Vec<Row> = load();\n    rows.sort();\n    rows.sort_by(|a, b| a.at.total_cmp(&b.at));\n    let mut n: Vec<String> = load();\n    // perf-ok: ties keep input order\n    n.sort();\n    n.sort_unstable();\n}\n";
    assert!(ids(source).is_empty());
}

#[test]
fn linear_dedupe_in_a_loop_is_flagged() {
    let source = "fn f(xs: &[u32]) {\n    let mut out: Vec<u32> = Vec::new();\n    for x in xs {\n        if !out.contains(x) {\n            out.push(*x);\n        }\n    }\n}\n";
    assert_eq!(ids(source), ["perf-linear-dedupe"]);
}

#[test]
fn dedupe_outside_a_loop_or_with_a_set_passes() {
    let source = "fn f(xs: &[u32]) {\n    let mut out: Vec<u32> = Vec::new();\n    if !out.contains(&1) {\n        out.push(1);\n    }\n    let mut seen = HashSet::new();\n    for x in xs {\n        if !seen.contains(x) {\n            seen.insert(*x);\n        }\n    }\n}\n";
    assert!(ids(source).is_empty());
}

#[test]
fn vec_lookup_in_a_loop_is_flagged() {
    let source = "fn f(ids: &[u32], keep: Vec<u32>) {\n    for id in ids {\n        if keep.contains(id) {\n            use_it(id);\n        }\n    }\n    let n = ids.iter().filter(|i| keep.contains(i)).count();\n}\n";
    assert_eq!(
        ids(source),
        ["perf-linear-lookup-in-loop", "perf-linear-lookup-in-loop"]
    );
}

#[test]
fn lookups_outside_loops_in_sets_or_marked_pass() {
    let source = "fn f(ids: &[u32], keep: Vec<u32>, set: HashSet<u32>) {\n    let once = keep.contains(&1);\n    for id in ids {\n        if set.contains(id) {\n            use_it(id);\n        }\n        // perf-ok: bounded, three entries\n        if keep.contains(id) {\n            use_it(id);\n        }\n        let rows: Vec<u32> = id.rows();\n        if rows.contains(&3) {\n            use_it(id);\n        }\n    }\n}\n";
    assert!(ids(source).is_empty());
}

#[test]
fn allocation_read_as_str_in_a_loop_is_flagged() {
    let source = "fn f(items: &[Item]) {\n    for item in items {\n        let key = item.name.to_lowercase();\n        if table.contains_key(&key) {\n            hit();\n        }\n    }\n}\n";
    assert_eq!(ids(source), ["perf-format-in-loop"]);
}

#[test]
fn allocation_that_is_stored_or_outside_a_loop_passes() {
    let source = "fn f(items: &[Item]) {\n    let once = items[0].name.to_lowercase();\n    use_it(&once);\n    for item in items {\n        let key = item.name.to_lowercase();\n        out.push(key);\n    }\n}\n";
    assert!(ids(source).is_empty());
}

#[test]
fn invariant_io_in_a_loop_is_flagged() {
    let source = "fn f(items: &[Item], dir: &Path) {\n    for item in items {\n        let text = fs::read_to_string(dir.join(\"index\"));\n        let home = std::env::var_os(\"HOME\");\n        use_it(item, text, home);\n    }\n}\n";
    assert_eq!(
        ids(source),
        ["perf-loop-invariant-io", "perf-loop-invariant-io"]
    );
}

#[test]
fn io_that_depends_on_the_loop_or_polls_passes() {
    let source = "fn f(items: &[Item], dir: &Path) {\n    for item in items {\n        let text = fs::read_to_string(dir.join(&item.name));\n        let more = fs::read_to_string(format!(\"{dir}/{item}\"));\n        use_it(text, more);\n    }\n    loop {\n        let state = fs::read_to_string(dir);\n        std::thread::sleep(WAIT);\n        use_it(state);\n    }\n}\n";
    assert!(ids(source).is_empty());
}

#[test]
fn clone_before_a_comparison_that_returns_is_flagged() {
    let source = "fn f(a: &Name, b: &Name) -> Option<Name> {\n    let owned = a.clone();\n    if owned == *b {\n        return None;\n    }\n    Some(owned)\n}\n";
    assert_eq!(ids(source), ["perf-clone-before-eq-return"]);
}

#[test]
fn clone_that_is_used_before_the_comparison_passes() {
    let source = "fn f(a: &Name, b: &Name) -> Option<Name> {\n    let owned = a.clone();\n    log(&owned);\n    use_it();\n    other();\n    if owned == *b {\n        return None;\n    }\n    Some(owned)\n}\n";
    assert!(ids(source).is_empty());
}

#[test]
fn production_items_after_tests_are_still_checked() {
    let code = r#"
        #[cfg(test)]
        mod fixture {
            fn work(items: &[u32], ids: &[u32]) {
                for id in ids {
                    if items.contains(id) {}
                }
            }
        }
        fn work(items: &[u32], ids: &[u32]) {
            for id in ids {
                if items.contains(id) {}
            }
        }
    "#;
    let (_, hits) = rules(code);
    assert!(!hits.is_empty());
    assert!(hits.iter().all(|hit| hit.line >= 9));
}

#[test]
fn test_modules_are_skipped() {
    let source = "#[cfg(test)]\nmod tests {\n    fn f(v: Vec<u32>, ids: &[u32]) {\n        for id in ids {\n            if v.contains(id) {}\n        }\n    }\n}\n";
    assert!(ids(source).is_empty());
}
