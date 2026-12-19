//! Tests of the item walker.

use super::*;

fn spans(source: &str) -> Vec<(String, String, usize, usize)> {
    items(source)
        .into_iter()
        .map(|i| (i.parent, i.name, i.start, i.end))
        .collect()
}

fn span(parent: &str, name: &str, start: usize, end: usize) -> (String, String, usize, usize) {
    (parent.into(), name.into(), start, end)
}

#[test]
fn impls_docs_attributes_and_nested_bodies() {
    let source = "/// Doc.\n#[derive(Clone)]\npub struct A;\nimpl<T: Fn()> Show for A<T> {\n    pub(crate) const fn get(&self) -> u8 {\n        fn inner() {}\n        0\n    }\n}\n";
    assert_eq!(
        spans(source),
        vec![
            span("", "A", 1, 3),
            span("", "A", 4, 9),
            span("A", "get", 5, 8)
        ]
    );
    assert_eq!(items(source)[0].doc, "Doc.");
    assert_eq!(items(source)[2].sig, "pub(crate) const fn get(&self) -> u8");
}

#[test]
fn test_modules_and_consts_with_braces() {
    let source = "const A: [u8; 2] = { [1, 2] };\n#[cfg(not(test))]\nfn real() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
    let found = items(source);
    assert_eq!(found[0].sig, "const A: [u8; 2]");
    let flags: Vec<bool> = found.iter().map(|i| i.test).collect();
    assert_eq!(flags, [false, false, true, true]);
}

#[test]
fn unclosed_blocks_end_at_the_last_line() {
    let source = "mod a {\n    fn b() {\n        let x = (1;\n\n    }\n";
    assert_eq!(
        spans(source),
        vec![span("", "a", 1, 5), span("a", "b", 2, 5)]
    );
}

#[test]
fn stray_closers_and_cut_input_keep_working() {
    let source = "}}} )] fn a() {} #[ fn b( { macro_rules! m struct\nfn c() {}";
    assert!(items(source).iter().any(|i| i.name == "a"));
    for cut in 0..source.len() {
        items(&source[..cut]);
    }
    assert_eq!(items(""), []);
    assert!(items("impl").iter().all(|i| i.name == "?"));
}
