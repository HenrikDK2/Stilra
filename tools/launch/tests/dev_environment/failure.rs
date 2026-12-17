use crate::support::{CWD_COMMAND, EnvironmentCase, Run};
use stilra_tool_common::json::Json;

#[test]
fn download_failure_gets_one_preparation_and_retry() {
    let e = EnvironmentCase::new();
    let cwd = e.success(&CWD_COMMAND, Run::new().mode("network-once"));
    assert_eq!(cwd, e.origin.display().to_string());
    assert_eq!(e.count("print-dev-env"), 2);
    assert_eq!(e.count("prep"), 1);
    e.assert_no_attempt_files();
}

#[test]
fn repeated_download_failure_does_not_publish() {
    let e = EnvironmentCase::new();
    let result = e.invoke(&CWD_COMMAND, Run::new().mode("network-always"));
    assert!(!result.status.success());
    assert_eq!(e.count("print-dev-env"), 2);
    assert_eq!(e.count("prep"), 1);
    assert!(e.published().is_empty());
    e.assert_no_attempt_files();
}

#[test]
fn failed_preparation_does_not_retry_or_publish() {
    let e = EnvironmentCase::new();
    let result = e.invoke(&CWD_COMMAND, Run::new().mode("prep-fails"));
    assert!(!result.status.success());
    assert_eq!(e.count("print-dev-env"), 1);
    assert_eq!(e.count("prep"), 1);
    assert!(e.published().is_empty());
}

#[test]
fn fallback_preserves_the_original_directory() {
    let e = EnvironmentCase::new();
    let cwd = e.success(&CWD_COMMAND, Run::new().mode("other-failure"));
    assert_eq!(cwd, e.origin.display().to_string());
    assert_eq!(e.count("develop"), 1);
    let events = e.events();
    let develop = events
        .iter()
        .find(|event| event.get("action").as_str() == Some("develop"))
        .unwrap();
    let mut expected = vec![
        "develop".to_string(),
        e.root().display().to_string(),
        "-c".into(),
    ];
    expected.extend(CWD_COMMAND.iter().map(|a| a.to_string()));
    let actual: Vec<String> = develop
        .get("args")
        .items()
        .iter()
        .map(|a: &Json| a.as_str().unwrap().to_string())
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn success_without_an_environment_is_not_published() {
    let e = EnvironmentCase::new();
    let result = e.invoke(&[], Run::new().mode("empty-success"));
    assert!(!result.status.success());
    assert!(e.published().is_empty());
}

#[test]
fn success_without_a_profile_is_not_published() {
    let e = EnvironmentCase::new();
    let result = e.invoke(&[], Run::new().mode("missing-profile"));
    assert!(!result.status.success());
    assert!(e.published().is_empty());
}
