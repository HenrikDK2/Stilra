use super::*;

fn package(name: &str, users: &[&str], lines: usize) -> Node {
    Node {
        lines,
        users: users.iter().map(|name| name.to_string()).collect(),
        program: name.starts_with("bin"),
    }
}

#[test]
fn limits_are_strict_and_diamonds_count_once() {
    let mut nodes = Nodes::from([
        ("lib".into(), package("lib", &["left", "right"], 5001)),
        ("left".into(), package("left", &["bin"], 10)),
        ("right".into(), package("right", &["bin"], 10)),
        ("bin".into(), package("bin", &[], 49980)),
    ]);
    assert!(measure(&nodes).unwrap().is_empty());
    nodes.get_mut("bin").unwrap().lines += 1;
    assert_eq!(measure(&nodes).unwrap().lines["lib"], 5001);
    nodes.get_mut("lib").unwrap().lines = 5000;
    assert!(measure(&nodes).unwrap().is_empty());
}

#[test]
fn adding_a_binary_does_not_make_a_library_final() {
    let mut nodes = Nodes::from([
        ("lib".into(), package("lib", &["bin", "bin-lib"], 7500)),
        ("lib-api".into(), package("lib-api", &["lib"], 5000)),
        ("bin".into(), package("bin", &[], 290)),
        ("bin-lib".into(), package("bin-lib", &["widget"], 120)),
        ("widget".into(), package("widget", &[], 10)),
    ]);
    let debt = measure(&nodes).unwrap();
    assert_eq!(
        debt.edges,
        BTreeSet::from([("lib".into(), "bin-lib".into())])
    );
    nodes.get_mut("lib-api").unwrap().lines += 1;
    assert!(measure(&nodes).unwrap_err().contains("5000"));
    nodes.get_mut("lib-api").unwrap().lines -= 1;
    nodes
        .get_mut("widget")
        .unwrap()
        .users
        .insert("lib-api".into());
    assert!(measure(&nodes).unwrap_err().contains("depends on lib"));
}

#[test]
fn new_edges_growth_and_stale_entries_are_rejected() {
    let base = Debt::parse("size\tapp\t5002\nedge\tlib\tuser\n").unwrap();
    let smaller = Debt::parse("size\tapp\t5001\n").unwrap();
    assert!(smaller.check(&smaller, Some(&base)).is_ok());
    assert!(smaller.check(&base, Some(&base)).is_err());
    let error = base.check(&base, Some(&smaller)).unwrap_err();
    assert!(error.contains("user") && error.contains("5002"), "{error}");
    assert!(Debt::parse("size\tapp\t5002\nsize\tapp\t5003").is_err());
    assert!(Debt::parse("unbounded\tapp\t5002").is_err());
}

#[test]
fn deepest_member_owns_source_tests_but_not_external_tests() {
    let paths = BTreeMap::from([
        (Path::new("lib"), "outer"),
        (Path::new("lib/src/nested"), "inner"),
    ]);
    let mut sources = Sources {
        owners: paths,
        nodes: Nodes::from([("inner".into(), Node::default())]),
    };
    for file in [
        "lib/src/nested/src/tests.rs",
        "lib/src/nested/tests/example.rs",
    ] {
        let path = Path::new(file);
        assert!(sources.relative("outer", path).is_none());
        let local = sources.relative("inner", path).unwrap();
        sources.count("inner", local, "first\nsecond");
    }

    assert_eq!(sources.nodes["inner"].lines, 2);
}

#[test]
fn api_lives_beside_its_implementation_and_is_actually_used() {
    let mut sources = Sources {
        owners: BTreeMap::from([(Path::new("lib"), "lib"), (Path::new("lib/api"), "lib-api")]),
        nodes: Nodes::from([("lib-api".into(), Node::default())]),
    };
    assert!(
        sources
            .check_layout()
            .unwrap_err()
            .contains("depend directly")
    );
    sources
        .nodes
        .get_mut("lib-api")
        .unwrap()
        .users
        .insert("lib".into());
    sources.check_layout().unwrap();
    sources.owners.insert(Path::new("other/api"), "lib-api");
    assert!(sources.check_layout().unwrap_err().contains("directory"));
}
