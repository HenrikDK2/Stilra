use super::*;

#[test]
fn both_rename_owners_transitive_dependents_and_untracked_journeys_are_selected() {
    let root = std::env::temp_dir().join(format!("kit-scope-{}", std::process::id()));
    let members = [
        "old name",
        "wm-journey",
        "caller",
        "grandchild",
        "unrelated",
    ];
    for package in members.into_iter().chain(["journey"]) {
        std::fs::create_dir_all(root.join(package).join("src")).unwrap();
        std::fs::write(root.join(package).join("src/lib.rs"), "").unwrap();
        let name = package.replace(' ', "-");
        let dependencies = match package {
            "caller" => "[dependencies]\nold-name = { path = '../old name' }\n",
            "grandchild" => "[build-dependencies]\ncaller = { path = '../caller' }\n",
            "journey" => "[dev-dependencies]\nwm-journey = { path = '../wm-journey' }\n",
            _ => "",
        };

        std::fs::write(
            root.join(package).join("Cargo.toml"),
            format!("[package]\nname = '{name}'\nversion = '0.1.0'\n{dependencies}"),
        )
        .unwrap();
    }

    let workspace = root.join("Cargo.toml");
    std::fs::write(
        &workspace,
        format!("[workspace]\nmembers = {members:?}\nresolver = '3'"),
    )
    .unwrap();
    std::fs::write(root.join("old name/src/renamed.rs"), "pub fn example() {}").unwrap();
    git(&root, &["init", "-q"]).unwrap();
    let mut add = vec!["add", "Cargo.toml"];
    add.extend(members);
    git(&root, &add).unwrap();
    git(
        &root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "base",
        ],
    )
    .unwrap();

    std::fs::rename(
        root.join("old name/src/renamed.rs"),
        root.join("wm-journey/src/renamed.rs"),
    )
    .unwrap();
    let generate_lock = || {
        let output = Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    generate_lock();
    std::fs::write(root.join(".git/info/exclude"), "Cargo.lock\njourney/\n").unwrap();
    let initial = Workspace::read(&root).unwrap();
    let expected = ["caller", "grandchild", "wm-journey", "old-name"]
        .map(str::to_owned)
        .into();
    assert_eq!(initial.affected(&root, "HEAD").unwrap(), expected);
    assert_eq!(
        initial.affected(&root.join("caller/.."), "HEAD").unwrap(),
        expected
    );

    std::fs::write(root.join(".git/info/exclude"), "Cargo.lock\n").unwrap();
    std::fs::write(
        workspace,
        format!(
            "[workspace]\nmembers = {:?}\nresolver = '3'",
            members.into_iter().chain(["journey"]).collect::<Vec<_>>()
        ),
    )
    .unwrap();
    std::fs::create_dir(root.join("journey/tests")).unwrap();
    std::fs::write(root.join("journey/tests/journey_new.rs"), "").unwrap();
    std::fs::write(root.join("journey/tests/unit.rs"), "").unwrap();
    generate_lock();
    let updated = Workspace::read(&root).unwrap();
    assert_eq!(updated.journeys, ["journey::journey_new".into()].into());
    assert!(updated.affected(&root, "HEAD").unwrap().contains("journey"));
    assert!(updated.affected(&root, "bad-base").is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn reads_the_package_name_only() {
    let manifest = "[workspace]\nname = \"no\"\n[package]\nversion = 1\nname = \"maths\"\n";
    assert_eq!(package_name(manifest), Some("maths".to_string()));
    assert_eq!(package_name("[workspace]\nmembers = []\n"), None);
}

#[test]
fn the_nearest_package_manifest_owns_a_file() {
    let read = |path: &str| match path {
        "packages/stilra-wm/core/Cargo.toml" => Some("[package]\nname = \"wm-core\"".to_string()),
        "Cargo.toml" => Some("[workspace]\n".to_string()),
        _ => None,
    };
    assert_eq!(
        owner("packages/stilra-wm/core/src/x/y.rs", "", read),
        Some("wm-core".into())
    );
    assert_eq!(
        owner("packages/stilra-wm/core/Cargo.toml", "", read),
        Some("wm-core".into())
    );
    assert_eq!(owner("notes/x.md", "", read), None);
    assert_eq!(owner("Cargo.lock", "", read), None);
    assert_eq!(owner("tools/devtools/execute", "", read), None);
}
