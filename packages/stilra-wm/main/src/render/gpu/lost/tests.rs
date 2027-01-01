use super::recover_or_fail;
use crate::render::gpu::start::watch_or_restore;
use std::io::{Error, ErrorKind};

#[stilra_unit::test]
fn persistent_fallback_failure_bounds_recovery_to_one_retry() {
    fn compose(counts: &mut (usize, usize), retry: bool) -> std::io::Result<()> {
        counts.0 += 1;
        let cause = Error::new(ErrorKind::OutOfMemory, "lavapipe compose failed");
        recover_or_fail(
            counts,
            retry,
            cause,
            |counts, _| counts.1 += 1,
            |counts| compose(counts, false),
        )
    }

    let mut counts = (0, 0);
    let err = compose(&mut counts, true).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::OutOfMemory);
    assert_eq!(counts.0, 2, "initial compose + one fallback retry");
    assert_eq!(counts.1, 2);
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
