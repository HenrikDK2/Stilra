use std::cell::Cell;

use super::*;

fn stopped() -> io::Error {
    io::Error::other("Invocation stopped")
}

fn reusable(output: &ProcessOutput) {
    assert!(output.group.lock().unwrap().is_none());
    assert!(!output.cancelled.load(Ordering::Relaxed));
    assert!(!output.forced.load(Ordering::Relaxed));
    let mut lines = Vec::new();
    let status = output
        .run(shell("printf 'next\\n'"), |line| lines.push(line.to_vec()))
        .unwrap();
    assert!(status.success());
    assert_eq!(lines, [b"next".to_vec()]);
    assert!(output.group.lock().unwrap().is_none());
}

#[test]
fn rejected_check_prevents_spawn_without_cancelling_the_owner() {
    let output = ProcessOutput::default();
    let error = output
        .try_run_checked(Command::new(""), |_| panic!("no child"), || Err(stopped()))
        .unwrap_err();
    assert_eq!(error.to_string(), "Invocation stopped");
    reusable(&output);
}

#[test]
fn quiet_child_observes_the_scoped_check() {
    let output = ProcessOutput::default();
    let mut checks = 0;
    let error = output
        .try_run_checked(
            shell("sleep 5; printf completed"),
            |_| panic!("the quiet child should have stopped"),
            || {
                checks += 1;
                if checks >= 3 { Err(stopped()) } else { Ok(()) }
            },
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "Invocation stopped");
    assert_eq!(checks, 3);
    reusable(&output);
}

#[test]
fn buffered_output_cannot_starve_the_scoped_check() {
    let output = ProcessOutput::default();
    let abort = Cell::new(false);
    let mut lines = Vec::new();
    let error = output
        .try_run_checked(
            shell("printf 'first\\nsecond\\nthird\\n'; sleep 5"),
            |line| {
                lines.push(line.to_vec());
                abort.set(true);
                Ok(())
            },
            || if abort.get() { Err(stopped()) } else { Ok(()) },
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "Invocation stopped");
    assert_eq!(lines, [b"first".to_vec()]);
    reusable(&output);
}

#[test]
fn output_eof_does_not_end_the_scoped_check() {
    let output = ProcessOutput::default();
    let eof = Cell::new(false);
    let error = output
        .try_run_checked(
            shell("printf ready; exec 1>&- 2>&-; sleep 5"),
            |line| {
                // This unterminated line is delivered only after output reached EOF.
                assert_eq!(line, b"ready");
                eof.set(true);
                Ok(())
            },
            || if eof.get() { Err(stopped()) } else { Ok(()) },
        )
        .unwrap_err();
    assert!(eof.get());
    assert_eq!(error.to_string(), "Invocation stopped");
    reusable(&output);
}

#[test]
fn a_late_scoped_abort_cannot_cancel_the_next_command() {
    let output = ProcessOutput::default();
    let abort = Cell::new(false);
    let status = output
        .try_run_checked(
            shell("printf finished"),
            |_| Ok(()),
            || if abort.get() { Err(stopped()) } else { Ok(()) },
        )
        .unwrap();
    assert!(status.success());
    abort.set(true);
    reusable(&output);
}

#[test]
fn terminal_cancellation_takes_precedence_over_the_scoped_check() {
    let output = ProcessOutput::default();
    output.cancel();
    let error = output
        .try_run_checked(
            Command::new(""),
            |_| panic!("no child"),
            || panic!("the owner is already cancelled"),
        )
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(
        output.run(shell("exit 0"), |_| {}).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn forced_cancellation_during_the_pre_spawn_check_remains_sticky() {
    let output = ProcessOutput::default();
    let error = output
        .try_run_checked(
            shell("sleep 5"),
            |_| panic!("cancelled output"),
            || {
                output.force_cancel();
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(output.group.lock().unwrap().is_none());
    assert!(output.forced.load(Ordering::Relaxed));
    assert_eq!(
        output.run(shell("exit 0"), |_| {}).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}
