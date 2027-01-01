#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{Agent, reap_agent, stop};
use std::{
    io,
    process::{Child, Command, Stdio},
};

fn exited(program: &str) -> Child {
    let mut child = Command::new(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.wait().unwrap();
    child
}

#[test]
fn both_credential_roles_retry_failed_children_only_once() {
    let mut agent = Agent {
        enabled: true,
        child: Some(exited("false")),
        network: Some(exited("false")),
        ..Agent::default()
    };
    let mut starts = Vec::new();
    agent.reap_with(|network| {
        starts.push(network);
        Ok(exited("false"))
    });
    assert_eq!(starts, [false, true]);
    assert!(agent.polkit_retried && agent.network_retried);
    assert!(agent.child.is_some() && agent.network.is_some());

    agent.reap_with(|_| panic!("failed replacements must not restart again"));
    assert!(agent.child.is_none() && agent.network.is_none());
    assert!(agent.polkit_retried && agent.network_retried);
}

#[test]
fn successful_and_disabled_agents_stay_stopped() {
    for (program, enabled) in [("true", true), ("false", false)] {
        let mut child = Some(exited(program));
        let mut retried = false;
        reap_agent(&mut child, &mut retried, enabled, "polkit", || {
            panic!("a deliberate exit or disabled agent must not restart")
        });
        assert!(child.is_none());
        assert!(!retried);
    }
}

#[test]
fn restart_errors_consume_the_single_retry() {
    let mut child = Some(exited("false"));
    let mut retried = false;
    reap_agent(&mut child, &mut retried, true, "polkit", || {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
    });
    assert!(child.is_none());
    assert!(retried);

    reap_agent(&mut child, &mut retried, true, "polkit", || {
        panic!("an unsuccessful restart must not loop")
    });
}

#[test]
fn a_running_agent_is_not_replaced() {
    let mut child = Some(
        Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut retried = false;
    reap_agent(&mut child, &mut retried, true, "polkit", || {
        panic!("the running agent must be preserved")
    });
    assert!(child.is_some());
    assert!(!retried);
    stop(&mut child);
}

#[test]
fn stop_kills_child_that_ignores_stdin_eof_within_grace() {
    let mut child = Some(
        Command::new("sleep")
            .arg("60")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let started = std::time::Instant::now();
    super::stop_with_grace(&mut child, std::time::Duration::from_millis(25));
    assert!(child.is_none());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "stop must not block waiting for a child that ignores EOF"
    );
}
