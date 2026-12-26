use super::*;
use crate::common::cargo::{Dependency, Target};

fn package(name: &str, parent: &str) -> Package {
    Package {
        name: name.to_owned(),
        manifest: repo::root().join(format!("libs/support/{name}/Cargo.toml")),
        dependencies: if parent.is_empty() {
            vec![]
        } else {
            vec![Dependency {
                name: parent.into(),
                kind: "dev".into(),
                req: "*".into(),
                uses_default_features: true,
            }]
        },
        edition: "2024".into(),
        targets: Vec::<Target>::new(),
    }
}

fn chain() -> Vec<Phase> {
    let packages = [
        package("parent", ""),
        package("child", "parent"),
        package("leaf", "child"),
    ];
    let changed = Names::from(["libs/support/parent/src/old.rs".to_owned()]);
    plan(&changed, &packages, &scope::References::new()).unwrap()
}

#[test]
fn owners_precede_transitive_consumers_and_skips_cannot_turn_failures_green() {
    let phases = chain();
    assert_eq!(phases[0].packages, Names::from(["parent".into()]));
    assert_eq!(
        phases[1].packages,
        Names::from(["child".into(), "leaf".into()])
    );
    for (go_on, expected) in [(true, 2), (false, 1)] {
        let mut calls = 0;
        let result = schedule(&phases, go_on, |_| {
            calls += 1;
            Ok(if calls == 1 { 3 } else { 0 })
        })
        .unwrap();
        assert_eq!(calls, expected);
        assert_eq!(result, 3);
    }

    assert_eq!(
        schedule(&phases, true, |phase| Ok(
            if phase.label == "quick-consumers" {
                9
            } else {
                0
            }
        ))
        .unwrap(),
        9
    );
}

#[test]
fn missing_ownership_needs_workspace_and_include_readers_are_owners() {
    let file = "fixtures/contract.txt".to_owned();
    let changed = Names::from([file.clone()]);
    let packages = [package("reader", "")];
    assert!(plan(&changed, &packages, &scope::References::new()).is_err());
    let refs = scope::References::from([(file, vec!["reader".into()])]);
    let phases = plan(&changed, &packages, &refs).unwrap();
    assert_eq!(phases[0].packages, Names::from(["reader".into()]));
}
