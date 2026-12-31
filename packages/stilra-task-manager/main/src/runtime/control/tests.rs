#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use stilra_test::KillOnDrop;

#[test]
fn denied_priority_without_an_installed_helper_explains_the_failure() {
    // A developer build without the dedicated helper must never invoke pkexec.
    if option_env!("STILRA_PRIORITY_HELPER").is_some() {
        return;
    }
    let child = KillOnDrop::spawn(std::process::Command::new("sleep").arg("30")).unwrap();
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id())).unwrap();
    let (key, _, _) = crate::metrics::stat_identity(&stat).unwrap();
    actions::apply_local(key, Action::Priority(19)).unwrap();
    let result = perform((
        Action::Priority(-10),
        vec![(key, stilra_sys::peercred::effective_uid())],
        0,
    ));
    // A suitably privileged test runner can raise priority locally.
    if result.success.is_empty() {
        assert!(
            result.message().contains("Process helper unavailable"),
            "{}",
            result.message()
        );
        assert!(!result.message().contains("Priority changed"));
    }
}

fn selection(pid: u32) -> Key {
    Key {
        pid,
        start_ticks: 100 + u64::from(pid),
    }
}

fn owned(pid: u32) -> (Key, u32) {
    (selection(pid), stilra_sys::peercred::effective_uid())
}

fn local(key: Key, _: Action) -> Result<(), actions::Failure> {
    let denial = io::ErrorKind::PermissionDenied;
    match key.pid {
        11 => Ok(()),
        12 => Err(actions::Failure::Other(denial.into())),
        _ => Err(actions::Failure::PriorityDenied(denial.into())),
    }
}

#[test]
fn one_prompt_retries_only_setpriority_denials_and_tracks_each_result() {
    let report = perform_with(
        (Action::Priority(-5), (11..=14).map(owned).collect(), 2),
        local,
        |action, denied| {
            assert_eq!(action, Action::Priority(-5));
            assert_eq!(denied, &[owned(13), owned(14)]);
            Ok(vec![Err(io::ErrorKind::NotFound.into()), Ok(())])
        },
    );
    assert_eq!(
        report.success,
        BTreeSet::from([selection(11), selection(14)])
    );
    assert_eq!(
        report.failed.iter().map(|(k, _)| k.pid).collect::<Vec<_>>(),
        [12, 13]
    );
    assert!(report.message().contains("2 changed"));
    assert!(report.message().contains("2 skipped"));
}

#[test]
fn cancelled_batch_keeps_only_local_successes_and_surfaces_cancellation() {
    let report = perform_with(
        (Action::Priority(0), (11..=14).map(owned).collect(), 0),
        local,
        |_, _| {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Authorization cancelled",
            ))
        },
    );
    assert_eq!(report.success, BTreeSet::from([selection(11)]));
    assert_eq!(report.failed.len(), 3);
    assert!(report.message().starts_with("Authorization cancelled"));
}

#[test]
fn unconfirmed_local_priority_is_not_credited_or_authorized() {
    let key = selection(11);
    let report = perform_with(
        (Action::Priority(0), vec![owned(11)], 0),
        |_, _| Err(actions::Failure::Unconfirmed),
        |_, _| panic!("an unconfirmed result must not request authorization"),
    );

    assert!(report.success.is_empty());
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].0, key);
    assert_eq!(
        report.message(),
        "Priority unconfirmed · Refresh to check · PID 11"
    );
}

#[test]
fn local_identity_failures_and_successes_never_request_privileges() {
    for action in [
        Action::End,
        Action::ForceEnd,
        Action::Suspend,
        Action::Resume,
        Action::Priority(0),
    ] {
        let report = perform_with((action, vec![owned(11), owned(12)], 0), local, |_, _| {
            panic!("unexpected prompt")
        });
        assert_eq!(report.success.len(), 1);
        assert_eq!(report.failed.len(), 1);
    }
}

#[test]
fn foreign_targets_share_one_prompt_and_never_run_locally() {
    let uid = stilra_sys::peercred::effective_uid().wrapping_add(1);
    let foreign = [(selection(12), uid), (selection(13), uid)];
    for action in [
        Action::Suspend,
        Action::Resume,
        Action::End,
        Action::ForceEnd,
        Action::Priority(5),
    ] {
        let report = perform_with(
            (action, vec![owned(11), foreign[0], foreign[1]], 0),
            |key, _| {
                assert_eq!(key, selection(11));
                Ok(())
            },
            |requested, targets| {
                assert_eq!(requested, action);
                assert_eq!(targets, foreign);
                Ok(vec![Ok(()), Err(io::ErrorKind::NotFound.into())])
            },
        );
        assert_eq!(
            report.success,
            BTreeSet::from([selection(11), selection(12)])
        );
        assert_eq!(report.failed[0].0, selection(13));
    }
}
