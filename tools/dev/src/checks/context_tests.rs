//! Guards for the context lookup: fences, dedup, retained manifests, invalid indexes.

use super::context::{closure, headings, parse_unique, read_index};
use super::context_show::render;
use crate::common::repo;
use std::collections::HashMap;
use std::path::PathBuf;

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

/// A small docs tree in a private temp directory.
fn fixture(name: &str, index: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("stilra-dev-context-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);

    std::fs::create_dir_all(root.join("docs/behavior")).unwrap();
    std::fs::create_dir_all(root.join("docs/performance")).unwrap();
    let docs = root.join("docs");
    std::fs::write(docs.join("a.md"), "# A\nalpha\n# B\nbeta\n").unwrap();
    std::fs::write(docs.join("behavior/behavior-x.md"), "# One\nfirst\n").unwrap();
    std::fs::write(root.join("docs/performance/trace-contract.md"), "# T\nt\n").unwrap();
    std::fs::write(root.join("docs/performance/trace-resources.md"), "# R\nr\n").unwrap();
    std::fs::write(
        docs.join("context-index.json"),
        index.replace("@/", "docs/"),
    )
    .unwrap();

    root
}

const GOOD: &str = r##"{"version":1,"contracts":{
  "a.one":{"kind":"spec","file":"@/a.md","heading":"A","requires":["a.two"]},
  "a.two":{"kind":"spec","file":"@/a.md","heading":"B"}}}"##;

#[test]
fn fenced_heading_is_not_a_section() {
    let found = headings(&["# A", "```", "# example", "```", "## B"]).unwrap();

    assert_eq!(found, [(0, "A".to_string()), (4, "B".to_string())]);
    assert!(headings(&["```", "# x"]).is_err());
}

#[test]
fn repository_index_is_valid_and_acyclic() {
    let index = read_index(repo::root()).unwrap();

    assert!(index.order.len() >= 100);
    assert_eq!(
        closure(&index, &index.order).unwrap().len(),
        index.order.len()
    );
}

#[test]
fn duplicate_roots_and_dependencies_emit_once() {
    let root = fixture("dedup", GOOD);
    let index = read_index(&root).unwrap();
    let (text, manifest) =
        render(&index, &ids(&["a.one", "a.two", "a.one"]), &HashMap::new()).unwrap();

    assert_eq!(text.matches("alpha").count(), 1);
    assert_eq!(text.matches("beta").count(), 1);
    assert_eq!(manifest.len(), 2);
}

#[test]
fn retained_manifest_omits_text_until_the_contract_changes() {
    let root = fixture("known", GOOD);
    let mut index = read_index(&root).unwrap();
    let (_, manifest) = render(&index, &ids(&["a.two"]), &HashMap::new()).unwrap();
    let known: HashMap<_, _> = manifest.into_iter().collect();
    let (same, _) = render(&index, &ids(&["a.two"]), &known).unwrap();

    assert!(same.contains("caller asserted retained context") && !same.contains("beta"));

    index
        .map
        .get_mut("a.two")
        .unwrap()
        .body
        .push_str("changed\n");

    assert!(
        render(&index, &ids(&["a.two"]), &known)
            .unwrap()
            .0
            .contains("changed")
    );
}

#[test]
fn invalid_index_and_missing_sections_fail() {
    let bad = [
        GOOD.replace("\"heading\":\"B\"", "\"heading\":\"Nope\""),
        GOOD.replace("[\"a.two\"]", "[\"missing.id\"]"),
        GOOD.replace(
            "@/a.md\",\"heading\":\"A\"",
            "../AGENTS.md\",\"heading\":\"A\"",
        ),
        GOOD.replace(
            "\"heading\":\"B\"",
            "\"heading\":\"B\",\"requires\":[\"a.one\"]",
        ),
    ];

    for (n, index) in bad.iter().enumerate() {
        assert!(
            read_index(&fixture(&format!("bad{n}"), index)).is_err(),
            "case {n}"
        );
    }

    assert!(
        read_index(&fixture("cycle", &bad[3]))
            .unwrap_err()
            .contains("cycle")
    );
}

#[test]
fn new_sections_get_derived_entries_and_duplicate_keys_fail() {
    let root = fixture("derived", GOOD);

    std::fs::write(
        root.join("docs").join("behavior/behavior-x.md"),
        "# One\nfirst\n# New requirement\nMust not be missed.\n",
    )
    .unwrap();

    assert!(
        read_index(&root)
            .unwrap()
            .map
            .contains_key("derived.x.new-requirement")
    );
    assert!(
        parse_unique("{\"x\":1,\"x\":2}")
            .unwrap_err()
            .contains("duplicate JSON key")
    );
}
