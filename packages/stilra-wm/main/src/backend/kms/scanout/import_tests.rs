//! Descriptor ownership and readiness at the explicit scanout fence boundary.

use super::{ShownAcquire, acquire_fence};
use std::{
    fs::File,
    os::{
        fd::{AsFd, AsRawFd},
        unix::net::UnixStream,
    },
    process::Command,
};
use stilra_sys::eventfd::EventFd;
use stilra_sys_dmabuf::dmabuf::sync_file_ready;
use stilra_test::{HANG_TIMEOUT, Watchdog};

#[stilra_unit::test]
fn explicit_acquire_keeps_an_owned_fence_for_the_request() {
    let fence = EventFd::new(0, false).unwrap();
    let owned = acquire_fence(fence.as_fd(), ShownAcquire::Fence(fence.as_fd()), true)
        .unwrap()
        .unwrap();
    assert_ne!(owned.as_raw_fd(), fence.as_fd().as_raw_fd());
    assert!(!sync_file_ready(owned.as_fd()).unwrap());
    fence.signal(1).unwrap();
    drop(fence);
    assert!(sync_file_ready(owned.as_fd()).unwrap());
}

#[stilra_unit::test]
fn pending_explicit_acquire_is_refused_without_a_plane_fence() {
    let fence = EventFd::new(0, false).unwrap();
    let result = acquire_fence(fence.as_fd(), ShownAcquire::Fence(fence.as_fd()), false);
    assert!(
        result.is_err(),
        "pending explicit work must not scan out without a fence"
    );
}

#[stilra_unit::test]
fn completed_explicit_acquire_needs_no_plane_fence() {
    let fence = EventFd::new(1, false).unwrap();
    let result = acquire_fence(fence.as_fd(), ShownAcquire::Fence(fence.as_fd()), false);
    assert!(result.unwrap().is_none());
}

#[stilra_unit::test]
fn failed_readiness_is_refused_without_a_plane_fence() {
    let (fence, peer) = UnixStream::pair().unwrap();
    peer.shutdown(std::net::Shutdown::Both).unwrap();
    drop(peer);
    assert!(sync_file_ready(fence.as_fd()).is_err());
    let result = acquire_fence(fence.as_fd(), ShownAcquire::Fence(fence.as_fd()), false);
    assert!(
        result.is_err(),
        "a readiness error cannot authorize scanout"
    );
}

#[stilra_unit::test]
fn implicit_acquire_keeps_its_export_fallback() {
    let file = File::open("/dev/null").unwrap();
    for accepts_fence in [false, true] {
        assert!(
            acquire_fence(file.as_fd(), ShownAcquire::Implicit, accepts_fence)
                .unwrap()
                .is_none()
        );
    }
}

#[stilra_unit::test]
fn explicit_acquire_clone_failure_is_not_reported_as_signaled() {
    const CHILD: &str = "STILRA_SCANOUT_NOFILES_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let _watchdog = Watchdog::start("scanout descriptor exhaustion", HANG_TIMEOUT);
        let name = concat!(
            module_path!(),
            "::explicit_acquire_clone_failure_is_not_reported_as_signaled"
        );
        let (_, name) = name.split_once("::").unwrap();
        let result = Command::new("sh")
            .args(["-c", "ulimit -n 64 && exec \"$@\"", "scanout-fence-limit"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(String::from_utf8_lossy(&result.stdout).contains("running 1 test"));
        return;
    }

    assert_eq!(stilra_sys::file_limit::soft().unwrap(), 64);
    let fence = File::open("/dev/null").unwrap();
    let mut held = Vec::new();
    while let Ok(file) = fence.try_clone() {
        held.push(file);
    }
    let result = acquire_fence(fence.as_fd(), ShownAcquire::Fence(fence.as_fd()), true);
    let signaled = acquire_fence(fence.as_fd(), ShownAcquire::Signaled, false);
    drop(held);
    assert!(
        matches!(result, Err(error) if error.raw_os_error() == Some(24)),
        "duplicating a required fence must report descriptor exhaustion"
    );
    assert!(signaled.unwrap().is_none());
}
