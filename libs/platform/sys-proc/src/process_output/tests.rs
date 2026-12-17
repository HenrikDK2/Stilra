use std::sync::atomic::AtomicBool;

use super::*;

fn shell(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);

    command
}

#[test]
fn watchdog_wait_leaves_the_exited_leader_for_the_owner_to_reap() {
    let mut child = shell("exit 37").spawn().unwrap();
    wait_exited(child.id(), None).unwrap();
    assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(37));
}

#[test]
fn captures_output_and_status() {
    let (status, out) =
        run_timeout(shell("printf hello"), Duration::from_secs(5), || false, 3).unwrap();
    assert!(status.success());
    assert_eq!(out, b"hel");
}

#[test]
fn output_progress_keeps_cancellation_checks_running() {
    let (reader, mut writer) = UnixStream::pair().unwrap();
    writer.write_all(b"first\nsecond\nthird\n").unwrap();
    drop(writer);
    let mut lines = Vec::new();
    let checks = std::cell::Cell::new(0);

    read_lines(
        reader,
        &mut |line| {
            assert!(checks.get() > lines.len());
            lines.push(line.to_vec());
            Ok(())
        },
        || {
            checks.set(checks.get() + 1);
            true
        },
    )
    .unwrap();

    assert_eq!(
        lines,
        [b"first".to_vec(), b"second".to_vec(), b"third".to_vec()]
    );
}

#[test]
fn forced_shutdown_cancels_the_owned_child_and_stays_cancelled() {
    let output = ProcessOutput::default();
    let error = output
        .run(shell("echo ready; sleep 30"), |_| output.force_cancel())
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(output.group.lock().unwrap().is_none());
    let error = output
        .run(shell("exit 0"), |_| {
            panic!("cancelled owner cannot start again")
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}

#[test]
fn timeout_escalates_past_ignored_sigterm() {
    let start = Instant::now();
    let error = run_timeout(
        shell("trap '' TERM; while :; do sleep 1; done"),
        Duration::from_millis(100),
        || false,
        0,
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn cancel_escalates_past_ignored_sigterm() {
    let output = ProcessOutput::default();
    let start = Instant::now();
    let error = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(100));
            output.cancel();
        });

        output
            .run(
                shell("trap '' TERM; echo up; while :; do sleep 1; done"),
                |_| {},
            )
            .unwrap_err()
    });
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn stop_kills_the_group() {
    let flag = AtomicBool::new(false);
    let start = Instant::now();
    let error = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(100));
            flag.store(true, Ordering::Relaxed);
        });
        run_timeout(
            shell("sleep 30"),
            Duration::from_secs(30),
            || flag.load(Ordering::Relaxed),
            1,
        )
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn secret_stdin_is_one_line_and_keeps_group_cancellation() {
    let output = ProcessOutput::default();
    let mut secret = stilra_sys::secret::SecretInput::new(4096);
    let command = || {
        shell("read -r value && [ \"${#value}\" = 6 ] && ! read -r more && echo ready && sleep 30")
    };
    assert!(output.run_with_secret(command(), &secret, |_| {}).is_err());
    assert!(secret.replace(0..0, &"a".repeat(4096)));
    assert!(output.run_with_secret(command(), &secret, |_| {}).is_err());
    secret.clear();
    assert!(secret.replace(0..0, "sample"));
    let error = output
        .run_with_secret(command(), &secret, |line| {
            assert_eq!(line, b"ready");
            output.cancel();
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}

mod scoped;

#[test]
fn stopped_or_expired_reader_never_spawns() {
    let absent = || Command::new("/no/such/helper");
    assert_eq!(
        run_timeout(absent(), Duration::from_secs(5), || true, 0)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
    let error = read_until(absent(), Instant::now(), |_| Ok(())).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}

#[test]
fn strict_reader_does_not_wait_for_a_descendant_holding_diagnostics() {
    let start = Instant::now();
    let error = read_until(
        shell("sleep 10 >/dev/null & exit 0"),
        start + Duration::from_millis(150),
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn strict_reader_rejects_output_before_the_deadline() {
    let start = Instant::now();
    let error = read_until(
        shell("printf x; sleep 10"),
        start + Duration::from_secs(5),
        |out| {
            out.read_exact(&mut [0])?;
            Err::<(), _>(io::ErrorKind::FileTooLarge.into())
        },
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn strict_reader_drains_diagnostics_and_preserves_nonzero_status() {
    let (status, value, diagnostics) = read_until(
        shell("head -c 262144 /dev/zero >&2; printf x; exit 7"),
        Instant::now() + Duration::from_secs(5),
        |out| {
            let mut value = [0];
            out.read_exact(&mut value)?;
            Ok(value)
        },
    )
    .unwrap();
    assert_eq!(status.code(), Some(7));
    assert_eq!(value, *b"x");
    assert_eq!(diagnostics.len(), 4096);
}

fn session_of(stat: &str) -> String {
    let after = stat.rsplit_once(')').unwrap().1;
    after.split_whitespace().nth(3).unwrap().to_owned()
}

#[test]
fn checked_children_start_in_their_own_session() {
    let output = ProcessOutput::default();
    let mine = session_of(&std::fs::read_to_string("/proc/self/stat").unwrap());
    let mut theirs = String::new();
    let status = output
        .try_run_checked(
            shell("cat /proc/$$/stat"),
            |line| {
                theirs.push_str(&String::from_utf8_lossy(line));
                Ok(())
            },
            || Ok(()),
        )
        .unwrap();
    assert!(status.success());
    assert_ne!(session_of(&theirs), mine);
}
