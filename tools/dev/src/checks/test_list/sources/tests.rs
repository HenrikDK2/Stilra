use super::*;

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.to_string()).collect()
}

fn function(path: &[&str], registered: bool) -> Function {
    Function {
        path: owned(path),
        registered,
    }
}

#[test]
fn test_functions_are_read_with_their_modules() {
    let source = parse(
        r##"
        //! #[test] fn in_a_comment() {}
        const TEXT: &str = "#[test] fn in_a_string() {}";
        macro_rules! case { ($name:ident) => { #[test] fn $name() {} #[test] fn catalog() {} }; }
        #[cfg(test)]
        mod tests {
            #[test]
            #[ignore = "slow [really]"]
            fn ignored() { if true { } }
            mod deep { #[stilra_unit::test] pub(crate) fn unit() {} }
            #[cfg(test)] fn helper() {}
            #[test_case(1)] fn other_attribute() {}
        }
        #[path = "elsewhere/mod.rs"]
        mod here;
        mod plain;
        #[test] async fn root() {}
        "##,
    );
    assert_eq!(
        source,
        Source {
            functions: vec![
                function(&["tests", "ignored"], false),
                function(&["tests", "deep", "unit"], true),
                function(&["root"], false),
            ],
            renamed: vec![("elsewhere/mod.rs".into(), "here".into())],
        }
    );
}

#[test]
fn a_test_counts_only_under_its_own_modules() {
    let target = |name: &str, kind: &str, source: &str| cargo::Target {
        name: name.into(),
        kinds: vec![kind.into()],
        doctest: false,
        source: Path::new("/r").join(source),
    };
    let package = cargo::Package {
        name: "p".into(),
        edition: "2024".into(),
        manifest: "/r/p/Cargo.toml".into(),
        dependencies: Vec::new(),
        targets: vec![
            target("p", "lib", "p/src/lib.rs"),
            target("journeys", "test", "p/tests/journeys/main.rs"),
            target("alone", "test", "p/tests/alone.rs"),
            target("other", "test", "p/tests/other.rs"),
        ],
    };

    let names = BTreeMap::from([
        (("p", "lib", "p"), BTreeSet::from(["state::tests::known"])),
        (
            ("p", "test", "journeys"),
            BTreeSet::from(["journey_a::slide"]),
        ),
        (
            ("p", "test", "alone"),
            BTreeSet::from(["alone", "nested::has_test"]),
        ),
        (("another", "test", "other"), BTreeSet::from(["alone"])),
    ]);
    let has = |file: &str, path: &[&str]| {
        listed(
            &package,
            Path::new("/r"),
            &names,
            file,
            &[modules(file)],
            &function(path, false),
        )
    };
    assert!(has("p/src/state.rs", &["tests", "known"]));
    assert!(has("p/src/state/tests.rs", &["known"]));
    assert!(has("p/tests/journeys/journey_a.rs", &["slide"]));
    assert!(has("p/tests/alone.rs", &["alone"]));
    assert!(!has("p/tests/other.rs", &["alone"]));
    assert!(!has("p/tests/journeys/fixture/journey_a.rs", &["slide"]));
    let renamed = [Renamed::new(
        "p/tests/alone.rs",
        ("fixture/inner.rs".into(), "nested".into()),
    )];
    let place = "p/tests/fixture/inner.rs";
    let paths = module_paths(modules(place), &renamed);
    assert!(listed(
        &package,
        Path::new("/r"),
        &names,
        place,
        &paths,
        &function(&["has_test"], false)
    ));

    // A library without tests of its own compiles none of these.
    assert!(!has("p/src/session.rs", &["tests", "known"]));
    assert!(!has("p/src/state.rs", &["tests", "unknown"]));
}

#[test]
fn a_module_from_another_place_has_the_name_its_parent_gives_it() {
    let renamed = [
        Renamed::new("p/tests/outer.rs", ("shared/mod.rs".into(), "inner".into())),
        Renamed::new("p/tests/shared/mod.rs", ("../far.rs".into(), "near".into())),
    ];
    let paths = |file: &str| module_paths(modules(file), &renamed);
    assert_eq!(
        paths("p/tests/shared/part.rs")[1],
        owned(&["p", "tests", "outer", "inner", "part"])
    );
    assert!(paths("p/tests/far.rs").contains(&owned(&["p", "tests", "outer", "inner", "near"])));
}

#[test]
fn only_registered_wm_library_tests_use_the_unit_executable() {
    let package = cargo::Package {
        name: "stilra-wm".into(),
        edition: "2024".into(),
        manifest: "/r/p/Cargo.toml".into(),
        dependencies: Vec::new(),
        targets: vec![cargo::Target {
            name: "wm".into(),
            kinds: owned(&["lib"]),
            doctest: false,
            source: "/r/p/src/lib.rs".into(),
        }],
    };
    let names = BTreeMap::from([(
        ("stilra-wm", "test", "unit"),
        BTreeSet::from(["state::known"]),
    )]);
    let has = |file: &str, registered| {
        listed(
            &package,
            Path::new("/r"),
            &names,
            file,
            &[modules(file)],
            &function(&["known"], registered),
        )
    };
    assert!(has("p/src/state.rs", true));
    assert!(!has("p/src/state.rs", false));
    assert!(!has("p/src/other.rs", true));
}

#[test]
fn another_package_compiles_only_what_it_takes_in_with_path() {
    let package = |name: &str| cargo::Package {
        name: name.into(),
        edition: "2024".into(),
        manifest: format!("/r/{name}/Cargo.toml").into(),
        dependencies: Vec::new(),
        targets: vec![cargo::Target {
            name: name.into(),
            kinds: owned(&["lib"]),
            doctest: false,
            source: format!("/r/{name}/src/lib.rs").into(),
        }],
    };
    let packages = [package("home"), package("user")];
    let names = BTreeMap::from([(
        ("user", "lib", "user"),
        BTreeSet::from(["shaders::scene::tests::layout"]),
    )]);
    let renamed = [Renamed::new(
        "user/src/lib.rs",
        ("../../home/shaders/mod.rs".into(), "shaders".into()),
    )];
    let has = |file: &str, path: &[&str]| {
        let paths = module_paths(modules(file), &renamed);
        let function = function(path, false);

        compiled(&packages, Path::new("/r"), &names, file, &paths, &function)
    };
    assert!(has("home/shaders/scene/tests.rs", &["layout"]));
    assert!(!has("home/shaders/scene/tests.rs", &["orphan"]));
    assert!(!has("home/loose/scene/tests.rs", &["layout"]));
}

#[test]
fn registered_tests_of_the_unit_executables_own_modules_are_listed() {
    let target = |name: &str, kind: &str, source: &str| cargo::Target {
        name: name.into(),
        kinds: owned(&[kind]),
        doctest: false,
        source: source.into(),
    };
    let package = cargo::Package {
        name: "stilra-wm".into(),
        edition: "2024".into(),
        manifest: "/r/p/Cargo.toml".into(),
        dependencies: Vec::new(),
        targets: vec![
            target("unit", "test", "/r/p/tests/unit/main.rs"),
            target("other", "test", "/r/p/tests/other/main.rs"),
        ],
    };
    let names = BTreeMap::from([(
        ("stilra-wm", "test", "unit"),
        BTreeSet::from(["user_data::known"]),
    )]);
    let has = |file: &str, name: &str| {
        listed(
            &package,
            Path::new("/r"),
            &names,
            file,
            &[modules(file)],
            &function(&[name], true),
        )
    };
    assert!(has("p/tests/unit/user_data.rs", "known"));
    assert!(!has("p/tests/unit/user_data.rs", "orphan"));
    assert!(!has("p/tests/other/user_data.rs", "known"));
}
