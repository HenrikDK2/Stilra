use super::{
    evidence::Evidence,
    proof::{Proof, STAGES, Stage},
};
use crate::common::json::Json;
use crate::fixture_io::Scratch;
use crate::stress::{
    parse,
    scene::{Scene, Window},
};
use std::collections::BTreeMap;
use std::fs;

fn scene(workspace: i64, windows: bool) -> Scene {
    Scene {
        workspace,
        frame: 0,
        focus: if workspace == 1 && windows { 9 } else { 0 },
        windows: if windows {
            [
                (
                    7,
                    Window {
                        workspace: 1,
                        rect: [0, 0, 80, 60],
                        floating: false,
                        fullscreen: false,
                    },
                ),
                (
                    9,
                    Window {
                        workspace: 1,
                        rect: [80, 0, 80, 60],
                        floating: false,
                        fullscreen: false,
                    },
                ),
            ]
            .into_iter()
            .collect()
        } else {
            BTreeMap::new()
        },
        ..Scene::default()
    }
}

#[test]
fn lifecycle_requires_exact_identity_placement_return_and_reaped_children() {
    let mut proof = Proof::new(2);
    assert!(proof.accept(Stage::Show, &scene(1, true), 2, 0).is_err());
    proof.accept(Stage::Empty, &scene(1, false), 0, 0).unwrap();
    assert!(proof.accept(Stage::Show, &scene(1, true), 1, 0).is_err());
    proof.accept(Stage::Show, &scene(1, true), 2, 0).unwrap();
    let mut wrong = scene(2, true);
    let window = wrong.windows.remove(&7).unwrap();
    wrong.windows.insert(8, window);
    assert!(proof.accept(Stage::Hide, &wrong, 2, 0).is_err());
    wrong = scene(2, true);
    wrong.windows.get_mut(&7).unwrap().workspace = 2;
    assert!(proof.accept(Stage::Hide, &wrong, 2, 0).is_err());
    proof.accept(Stage::Hide, &scene(2, true), 2, 0).unwrap();
    proof.accept(Stage::Idle, &scene(2, true), 2, 0).unwrap();
    wrong = scene(1, true);
    wrong.focus = 7;
    assert!(proof.accept(Stage::Return, &wrong, 2, 0).is_err());
    wrong = scene(1, true);
    wrong.windows.get_mut(&7).unwrap().rect[2] += 1;
    assert!(proof.accept(Stage::Return, &wrong, 2, 0).is_err());
    proof.accept(Stage::Return, &scene(1, true), 2, 0).unwrap();
    assert!(
        proof
            .accept(Stage::Destroy, &scene(1, false), 2, 0)
            .is_err()
    );
    assert!(proof.accept(Stage::Destroy, &scene(1, true), 0, 2).is_err());
    proof
        .accept(Stage::Destroy, &scene(1, false), 0, 2)
        .unwrap();
    proof.accept(Stage::Final, &scene(1, false), 0, 2).unwrap();
}

#[test]
fn failed_workload_retains_completed_observations_and_error_context() {
    let root = Scratch::new("hidden-evidence").unwrap();
    let args = [
        ".".into(),
        "--hidden-workspace".into(),
        "--windows".into(),
        "2".into(),
        "--out".into(),
        root.path().display().to_string(),
    ];
    let options = parse(&args).unwrap();
    let mut evidence = Evidence::new(&options).unwrap();
    evidence.begin(Stage::Empty).unwrap();
    evidence.observe(Stage::Empty, &scene(1, false)).unwrap();
    evidence.clients = vec![31, 32];
    evidence.begin(Stage::Show).unwrap();
    evidence.observe(Stage::Show, &scene(1, true)).unwrap();
    evidence.begin(Stage::Hide).unwrap();
    evidence
        .finish(Some("workspace stayed visible\nlast scene preserved"))
        .unwrap();
    let saved = Json::parse(&fs::read_to_string(&evidence.path).unwrap()).unwrap();
    assert_eq!(saved.get("status").as_str(), Some("failed"));
    assert_eq!(saved.get("failed_stage").as_str(), Some("hide workspace"));
    assert_eq!(saved.get("observations").items().len(), 2);
    assert_eq!(saved.get("client_pids").items().len(), 2);
    assert!(
        saved.get("errors").items()[0]
            .as_str()
            .unwrap()
            .contains("last scene preserved")
    );
    assert_eq!(
        saved.get("completed_phases").items()[1].as_str(),
        Some("show windows")
    );
}

#[test]
fn complete_evidence_preserves_the_full_order_and_exact_surface_integer_values() {
    let root = Scratch::new("hidden-complete").unwrap();
    let options = parse(&[
        ".".into(),
        "--hidden-workspace".into(),
        "--out".into(),
        root.path().display().to_string(),
    ])
    .unwrap();
    let mut evidence = Evidence::new(&options).unwrap();
    for stage in STAGES {
        evidence.begin(stage).unwrap();
        evidence.observe(stage, &scene(1, false)).unwrap();
    }
    evidence.finish(None).unwrap();
    let saved = Json::parse(&fs::read_to_string(&evidence.path).unwrap()).unwrap();
    assert_eq!(saved.get("status").as_str(), Some("complete"));
    assert_eq!(saved.get("failed_stage"), &Json::Null);
    assert_eq!(saved.get("completed_phases").items().len(), 7);
    let mut large = scene(1, true);
    let window = large.windows.remove(&7).unwrap();
    large.windows.insert(9_007_199_254_740_993, window);
    evidence.observe(Stage::Show, &large).unwrap();
    assert!(
        fs::read_to_string(&evidence.path)
            .unwrap()
            .contains("\"id\":9007199254740993")
    );
}

#[test]
fn unavailable_hardware_preserves_requested_workload_and_failure_metadata() {
    let root = Scratch::new("hidden-unavailable").unwrap();
    let options = parse(&[
        ".".into(),
        "--hidden-workspace".into(),
        "--render-node".into(),
        "/dev/dri/renderD999999999".into(),
        "--out".into(),
        root.path().display().to_string(),
    ])
    .unwrap();
    let error = super::run(&options).unwrap_err();
    assert!(error.contains("requested render node"));
    let saved =
        Json::parse(&fs::read_to_string(root.path().join("hidden-workspace.json")).unwrap())
            .unwrap();
    assert_eq!(saved.get("status").as_str(), Some("failed"));
    assert_eq!(saved.get("failed_stage").as_str(), Some("setup"));
    assert!(saved.get("completed_phases").items().is_empty());
    assert_eq!(
        saved.get("renderer").get("requested_mode").as_str(),
        Some("vulkan")
    );
    assert_eq!(
        saved.get("renderer").get("hardware_verified").as_bool(),
        Some(false)
    );
    assert_eq!(
        saved.get("errors").items()[0].as_str(),
        Some(error.as_str())
    );
}
