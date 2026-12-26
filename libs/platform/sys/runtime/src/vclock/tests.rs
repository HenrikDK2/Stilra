use super::*;
use crate::event::{SuspendTimer, wait_readable};
use std::{os::fd::AsFd, process::Command, sync::Barrier, time::Duration};

pub(super) static START: OnceLock<Barrier> = OnceLock::new();

#[test]
fn first_deadline_survives_a_skip_before_the_helper_starts() {
    // Isolate the once-per-process mapping and helper.
    const CHILD: &str = "STILRA_TEST_FIRST_TIMER";
    if std::env::var_os(CHILD).is_none() {
        let path = std::env::temp_dir().join(format!("stilra-first-timer-{}", std::process::id()));
        let mut page = [0; PAGE_SIZE];
        page[..4].copy_from_slice(&MAGIC.to_ne_bytes());
        page[SHARED_FROZEN..SHARED_FROZEN + 8].copy_from_slice(&1u64.to_ne_bytes());
        let mut file = std::fs::File::create_new(&path).unwrap();
        std::io::Write::write_all(&mut file, &page).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .env("STILRA_VCLOCK", &path)
            .arg("first_deadline_survives_a_skip_before_the_helper_starts")
            .status();
        std::fs::remove_file(path).unwrap();
        assert!(child.unwrap().success());
        return;
    }
    let clock = get().unwrap();
    let gate = START.get_or_init(|| Barrier::new(2));
    let mut timer = SuspendTimer::new().unwrap();
    timer.set(10_000_000_000).unwrap();
    assert!(!wait_readable(timer.as_fd(), Duration::ZERO).unwrap());
    clock
        .double(OFFSET)
        .store(10_000_000_000, Ordering::Release);
    clock.word(GENERATION).fetch_add(1, Ordering::AcqRel);
    gate.wait();
    assert!(wait_readable(timer.as_fd(), Duration::from_secs(2)).unwrap());
    timer.consume().unwrap();
    assert!(!wait_readable(timer.as_fd(), Duration::ZERO).unwrap());

    // Re-arm the same suspend timer for two successive minute boundaries.
    #[cfg(feature = "virtual-time-control")]
    for _ in 0..2 {
        timer.set(60_000_000_000).unwrap();
        control::advance(Duration::from_nanos(59_999_999_999)).unwrap();
        assert!(!wait_readable(timer.as_fd(), Duration::ZERO).unwrap());
        control::advance(Duration::from_nanos(1)).unwrap();
        assert!(wait_readable(timer.as_fd(), Duration::from_secs(2)).unwrap());
        timer.consume().unwrap();
        assert!(!control::timers_due().unwrap());
    }
}
