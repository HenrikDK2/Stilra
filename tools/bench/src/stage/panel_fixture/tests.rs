use super::*;
use crate::external::panel_fixture as external;
use crate::fixture_io::Scratch;
use crate::stage::report::sha256;
use std::collections::BTreeMap;

type Tree = BTreeMap<String, Option<Vec<u8>>>;
type Fixture = fn(&Path) -> Result<()>;
const FIXTURES: [(&str, Fixture); 2] = [("stage", fixture), ("external", external::fixture)];
const COMPLETE_TREE: &str = "7410a2a49abcf55fc3cda1d722dc03b228764e4feb39d39f8c9b9d65215e0b02";

fn read_tree(root: &Path, folder: &Path, tree: &mut Tree) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();

        if path.is_dir() {
            tree.insert(name, None);
            read_tree(root, &path, tree);
        } else {
            tree.insert(name, Some(fs::read(path).unwrap()));
        }
    }
}

fn snapshot(root: &Path) -> Tree {
    if root.is_file() {
        return Tree::from([(".".to_owned(), Some(fs::read(root).unwrap()))]);
    }

    let mut tree = Tree::new();
    read_tree(root, root, &mut tree);

    tree
}

fn tree_digest(tree: &Tree) -> String {
    let mut bytes = Vec::new();

    for (name, contents) in tree {
        bytes.extend(name.as_bytes());
        bytes.push(0);

        if let Some(contents) = contents {
            bytes.push(b'F');
            bytes.extend(contents);
        } else {
            bytes.push(b'D');
        }

        bytes.push(0);
    }

    sha256(&bytes)
}

#[test]
fn complete_fixture_bytes_and_repeated_destinations_are_preserved() {
    let scratch = Scratch::new("panel-fixture-bytes-").unwrap();

    for (name, make) in FIXTURES {
        let root = scratch.path().join(name);
        make(&root).unwrap();
        let tree = snapshot(&root);
        let files: Vec<_> = tree
            .iter()
            .filter_map(|(n, b)| Some((n, b.as_ref()?)))
            .collect();
        let total: usize = files.iter().map(|(_, bytes)| bytes.len()).sum();
        let mut bytes = Vec::new();

        for (path, contents) in &files {
            bytes.extend(path.as_bytes());
            bytes.push(0);
            bytes.extend(*contents);
        }

        assert_eq!((files.len(), total), (17, 24_586));
        assert_eq!(
            sha256(&bytes),
            "4418ac600ecf043da674d7396e03880d23134c29891c81d15d8cc51990c29ea3"
        );
        assert_eq!(tree_digest(&tree), COMPLETE_TREE);

        if name == "stage" {
            let error = fs::create_dir(root.join("applications")).unwrap_err();

            assert_eq!(make(&root).unwrap_err(), error.to_string());
        } else {
            make(&root).unwrap();
        }

        assert_eq!(snapshot(&root), tree);
    }
}

#[test]
fn preexisting_applications_preserves_the_partial_startup_tree() {
    let scratch = Scratch::new("panel-fixture-applications-").unwrap();

    for (name, make) in FIXTURES {
        let root = scratch.path().join(name);
        let applications = root.join("applications");
        fs::create_dir_all(&applications).unwrap();
        let expected = if name == "stage" {
            let error = fs::create_dir(&applications).unwrap_err();
            assert_eq!(make(&root).unwrap_err(), error.to_string());

            "eaf00037a9eee7ffdba041f82714a2cf4fda6afc4437aa32dbed864cecf4f6c2"
        } else {
            make(&root).unwrap();

            COMPLETE_TREE
        };

        assert_eq!(tree_digest(&snapshot(&root)), expected);
    }
}

struct Failure {
    path: &'static str,
    file: bool,
    stage_context: bool,
    tree: &'static str,
}

const FAILURES: [Failure; 5] = [
    Failure {
        path: "applications",
        file: true,
        stage_context: false,
        tree: "22cb32ca89875a15722a3152f3c44c20c9ae2861e2067449cbf4d23a9c1b687d",
    },
    Failure {
        path: "icons/Papirus-Dark/index.theme",
        file: false,
        stage_context: false,
        tree: "b92c7b2b993ad294b7086513d5c3f6d9068cb39ad262c388430a4109b48adedd",
    },
    Failure {
        path: "icons/Papirus-Dark/scalable/apps/svg-app.svg",
        file: false,
        stage_context: true,
        tree: "3b84691c295f3e47c4486d0ee5c2d38555984b7e858f80a7ec0aa87f01056773",
    },
    Failure {
        path: "icons/Plain/32x32/apps/svg-app.png",
        file: false,
        stage_context: true,
        tree: "bcd599a9bd701d87159833d761ffd3f7707bdf962e80383fccaeedda61b4b74b",
    },
    Failure {
        path: "",
        file: true,
        stage_context: false,
        tree: "412f546d31a2dc371f5f7607666d679b8791cafe3a1637f0384e2911225f914c",
    },
];

fn prepare(root: &Path, failure: &Failure) -> String {
    let path = if failure.path.is_empty() {
        root.to_path_buf()
    } else {
        root.join(failure.path)
    };

    if !failure.file {
        fs::create_dir_all(&path).unwrap();

        return fs::write(&path, b"unused").unwrap_err().to_string();
    }

    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"occupied").unwrap();

    if failure.path.is_empty() {
        fs::create_dir_all(root.join("icons/Papirus-Dark"))
            .unwrap_err()
            .to_string()
    } else {
        fs::create_dir(path).unwrap_err().to_string()
    }
}

#[test]
fn failures_preserve_error_context_and_partial_creation_order() {
    let scratch = Scratch::new("panel-fixture-errors-").unwrap();

    for (index, failure) in FAILURES.iter().enumerate() {
        for (name, make) in FIXTURES {
            let root = scratch.path().join(format!("{index}-{name}"));
            let error = prepare(&root, failure);
            let path = if failure.path.is_empty() {
                root.join("icons/Papirus-Dark")
            } else {
                root.join(failure.path)
            };
            let expected = if name == "external" || failure.stage_context {
                format!("{}: {error}", path.display())
            } else {
                error
            };

            assert_eq!(make(&root).unwrap_err(), expected, "{name}");
            assert_eq!(tree_digest(&snapshot(&root)), failure.tree, "{name}");
        }
    }
}

#[test]
fn startup_geometry_keeps_its_signed_coordinates() {
    assert_eq!(CENTER_X, 44);
    assert_eq!(center(-1), 65);
    assert_eq!(center(1), external::center(1) as i64);
}
