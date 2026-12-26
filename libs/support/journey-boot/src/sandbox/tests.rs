use super::{Sandbox, startup};
use std::io;
use std::os::fd::AsFd;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::time::Duration;
use stilra_sys::{event::Poll, peercred::PeerProcess};
use stilra_test::KillOnDrop;

fn waiting_child() -> KillOnDrop {
    let (child, line) = KillOnDrop::spawn_ready(
        Command::new("sh")
            .args(["-c", "printf 'ready\\n'; read ignored"])
            .stdin(Stdio::piped()),
    )
    .expect("owned fixture child");
    assert_eq!(line, "ready");
    child
}

// A local process fixture, not a namespace: the barrier must wait for this separate
// owned process even though its outer-process stand-in has already exited.
fn exited_outer() -> (Sandbox, KillOnDrop) {
    let child = waiting_child();
    let init = PeerProcess::from_pid(child.id()).unwrap();
    let exited = Poll::new().unwrap();
    exited.watch(init.as_fd(), 0).unwrap();
    let mut bwrap = KillOnDrop::spawn(&mut Command::new("true")).unwrap();
    assert!(bwrap.wait().unwrap().success());
    (
        Sandbox {
            bwrap,
            init,
            exited,
            stopped: false,
            namespace: 0,
            startup: Duration::ZERO,
        },
        child,
    )
}

// Risk: accepting a malformed or unbounded process identity permits a wrong signal target.
#[test]
fn bounded_info_requires_one_positive_integer_pid() {
    for frame in [
        "",
        "{}",
        "[]",
        r#"{"child-pid":0}"#,
        r#"{"child-pid":-1}"#,
        r#"{"child-pid":1.5}"#,
        r#"{"child-pid":1.0000000000000000001}"#,
        r#"{"child-pid":+7}"#,
        r#"{"child-pid":07}"#,
        r#"{"child-pid":1e1}"#,
        r#"{"child-pid":2147483648}"#,
        r#"{"child-pid":1e999}"#,
        r#"{"child-pid":"7"}"#,
        r#"{"child-pid":7,"child-pid":8}"#,
        r#"{"child-pid":7} trailing"#,
    ] {
        assert_eq!(
            startup::read_pid(frame.as_bytes()).unwrap_err().kind(),
            io::ErrorKind::InvalidData,
            "{frame}"
        );
    }
    assert_eq!(startup::read_pid(&b"{\"child-pid\":7}\n"[..]).unwrap(), 7);
    let fields = ["cgroup", "ipc", "mnt", "net", "pid", "uts"]
        .map(|name| format!(",\n    \"{name}-namespace\": {}", u64::MAX))
        .join("");
    let frame = format!("{{\n    \"child-pid\": {}{fields}\n}}\n", i32::MAX);
    assert_eq!(
        startup::read_pid(frame.as_bytes()).unwrap(),
        i32::MAX as u32
    );
    assert!(startup::read_pid(&vec![b' '; 513][..]).is_err());
    assert!(startup::read_pid(&b"\xff"[..]).is_err());
}

// Risk: a validation failure signals a process in the harness's own namespace.
#[test]
fn shared_namespace_is_rejected_without_signalling() {
    let mut child = waiting_child();
    let error = startup::identity(std::process::id(), child.id())
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains("shares the harness pid namespace")
    );
    assert!(child.try_wait().unwrap().is_none());
}

// Risk: an outer-process wait is mistaken for the namespace init's exit barrier.
#[test]
fn stop_waits_for_init_after_outer_exit() {
    let (mut sandbox, mut child) = exited_outer();
    assert!(sandbox.init.is_alive());
    sandbox.stop().unwrap();
    assert!(!sandbox.init.is_alive());
    assert_eq!(child.try_wait().unwrap().unwrap().signal(), Some(9));
    sandbox.stop().unwrap();
}

// Risk: a preparation error drops its process owner without waiting for init exit.
#[test]
fn failed_preparation_keeps_original_error_and_waits_for_init() {
    fn fail(_sandbox: Sandbox) -> io::Result<()> {
        Err(io::Error::other("original preparation error"))
    }
    let (sandbox, mut child) = exited_outer();
    assert_eq!(
        fail(sandbox).unwrap_err().to_string(),
        "original preparation error"
    );
    assert_eq!(child.try_wait().unwrap().unwrap().signal(), Some(9));
}

#[test]
fn unavailable_proc_is_not_an_empty_namespace() {
    let dir = stilra_test::Sandbox::new("missing-proc");
    assert!(super::scan(&dir.join("missing"), 42).is_err());
    assert!(super::scan(dir.path(), 42).unwrap().is_empty());
    let ns = dir.create_dir("1/ns");
    std::os::unix::fs::symlink("bad", ns.join("pid")).unwrap();
    assert!(super::scan(dir.path(), 42).is_err());
}

#[test]
fn inaccessible_process_can_exit_before_owner_lookup() {
    let root = stilra_test::Sandbox::new("vanished-pid");
    root.create_dir("123");
    root.create_dir("456");
    let pids = super::scan_with(root.path(), 42, |path| {
        if path.ends_with("123") {
            std::fs::remove_dir(path)?;
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(42)
    })
    .unwrap();
    assert_eq!(pids, [456]);
    let denied = super::scan_with(root.path(), 42, |_| {
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn restricted_host_task_cannot_be_a_sandbox_member() {
    let root = stilra_test::Sandbox::new("host-task");
    root.create_dir("123");
    root.create_dir("456");
    std::fs::write(root.join("123/status"), b"Name:\t\xff\nNSpid:\t123\n").unwrap();
    let probe = |path: &std::path::Path| {
        if path.ends_with("123") {
            Err(io::ErrorKind::PermissionDenied.into())
        } else {
            Ok(42)
        }
    };
    assert_eq!(super::scan_with(root.path(), 42, probe).unwrap(), [456]);
    let host = super::namespace_of(std::process::id()).unwrap();
    let error = super::scan_with(root.path(), host, probe).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn a_hidden_sandbox_candidate_cannot_be_counted_as_absent() {
    let root = stilra_test::Sandbox::new("hidden-task");
    root.create_dir("123");
    for status in [
        "NSpid:\t123\t1\n",
        "NSpid:\t123\t2\t1\n",
        "NSpid:\t12\n",
        "NSpid:\t123\nNSpid:\t123\t7\n",
        "NSpid:\t123oops\n",
        "Name:\t123\n",
        "",
    ] {
        std::fs::write(root.join("123/status"), status).unwrap();
        let error = super::scan_with(root.path(), 42, |_| {
            Err(io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(
            error.unwrap_err().kind(),
            io::ErrorKind::PermissionDenied,
            "{status:?}"
        );
    }
}

#[test]
fn a_missing_namespace_requires_exit_or_proof_of_a_host_task() {
    let root = stilra_test::Sandbox::new("missing-namespace");
    root.create_dir("123");
    std::fs::write(root.join("123/status"), "NSpid:\t123\t1\n").unwrap();
    assert_eq!(
        super::scan(root.path(), 42).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    std::fs::write(root.join("123/status"), "NSpid:\t123\n").unwrap();
    assert!(super::scan(root.path(), 42).unwrap().is_empty());
    assert!(super::scan_with(root.path(), 42, |_| Err(io::Error::other("I/O"))).is_err());
    let pids = super::scan_with(root.path(), 42, |path| {
        std::fs::remove_dir_all(path)?;
        Err(io::ErrorKind::NotFound.into())
    });
    assert!(pids.unwrap().is_empty());
}

#[test]
fn task_exit_during_status_lookup_requires_the_pid_to_be_gone() {
    let root = stilra_test::Sandbox::new("observer-race");
    let path = root.create_dir("123");
    assert!(!super::host_only_or_gone(&path, 123).unwrap());
    std::fs::create_dir(path.join("status")).unwrap();
    assert!(super::host_only_or_gone(&path, 123).is_err());
    let pids = super::scan_with(root.path(), 42, |path| {
        std::fs::remove_dir_all(path)?;
        Err(io::Error::from_raw_os_error(3))
    });
    assert!(pids.unwrap().is_empty());
    assert!(super::host_only_or_gone(&path, 123).unwrap());
}
