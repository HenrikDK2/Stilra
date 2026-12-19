use super::recover_or_fail;
use crate::render::gpu::watch_or_restore;
use std::io::{Error, ErrorKind};

#[stilra_unit::test]
fn persistent_fallback_failure_bounds_recovery_to_one_retry() {
    fn compose(retry: bool, attempts: &mut usize, recoveries: &mut usize) -> std::io::Result<()> {
        *attempts += 1;
        let cause = Error::new(ErrorKind::OutOfMemory, "lavapipe compose failed");
        recover_or_fail(
            retry,
            cause,
            |_| *recoveries += 1,
            || compose(false, attempts, recoveries),
        )
    }

    let mut attempts = 0;
    let mut recoveries = 0;
    let err = compose(true, &mut attempts, &mut recoveries).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::OutOfMemory);
    assert_eq!(attempts, 2, "initial compose + one fallback retry");
    assert_eq!(recoveries, 2);
}

#[stilra_unit::test]
fn poll_watch_error_restores_renderer_instead_of_dropping_it() {
    let mut slot = None;
    let err = watch_or_restore(&mut slot, 42_u32, || Err(Error::other("epoll full"))).unwrap_err();
    assert_eq!(err.to_string(), "epoll full");
    assert_eq!(slot, Some(42));

    let gpu = watch_or_restore(&mut slot, 7_u32, || Ok(())).unwrap();
    assert_eq!(gpu, 7);
    assert_eq!(slot, Some(42));
}
