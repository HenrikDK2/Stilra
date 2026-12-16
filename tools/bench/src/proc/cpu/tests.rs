use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn stat(user: &str, system: &str) -> String {
    let mut words = vec!["0"; 22];
    words[0] = "S";
    words[11] = user;
    words[12] = system;
    words[13] = "900";
    words[14] = "800";
    format!("42 (worker (with) spaces) {}", words.join(" "))
}

#[test]
fn process_cpu_parser_keeps_own_ticks_and_rejects_malformed_or_overflow_values() {
    assert_eq!(stat_ticks(&stat("3", "4")).unwrap(), 7);
    assert_eq!(stat_ticks(&stat("0", "0")).unwrap(), 0);
    for bad in [
        "no stat".to_owned(),
        "42 (worker) S 0".to_owned(),
        stat("-1", "0"),
        stat("1.5", "0"),
        stat("bad", "0"),
        stat("18446744073709551615", "1"),
        stat("18446744073709551616", "0"),
        stat("1", "1").replace(") S", ") 0"),
        stat("1", "1").replacen("42", "0", 1),
    ] {
        assert!(stat_ticks(&bad).is_err(), "{bad}");
    }
    assert_eq!(nanoseconds(7, 100).unwrap(), 70_000_000);
    assert_eq!(nanoseconds(1, 3).unwrap(), 333_333_333);
    assert!(nanoseconds(1, 0).is_err());
    assert!(nanoseconds(u64::MAX, 1).is_err());
}

#[test]
fn tick_frequency_failures_stay_errors_and_only_success_is_cached() {
    for bad in [
        b"0".as_slice(),
        b"-1",
        b"+100",
        b"1.5",
        b"100 200",
        b"",
        b"\xff",
    ] {
        assert!(parse_hertz(bad).is_err());
    }
    let cache = OnceLock::new();
    assert!(cached_hertz(&cache, || Err("getconf failed".into())).is_err());
    assert!(cache.get().is_none());
    assert!(cached_hertz(&cache, || Ok(b"bad".to_vec())).is_err());
    assert!(cache.get().is_none());
    assert_eq!(cached_hertz(&cache, || Ok(b"100\n".to_vec())).unwrap(), 100);
    assert_eq!(
        cached_hertz(&cache, || panic!("successful frequency was not cached")).unwrap(),
        100
    );
}

#[test]
fn missing_process_cpu_is_an_error_not_an_observed_zero() {
    assert!(time(0).unwrap_err().contains("invalid"));
    assert!(time(u32::MAX).is_err());
}

fn worker_ticks() -> u64 {
    stat_ticks(&fs::read_to_string("/proc/thread-self/stat").unwrap()).unwrap()
}

fn consume_ticks() -> u64 {
    let begin = worker_ticks();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut value = 1_u64;
    for _ in 0..1_000_000 {
        for _ in 0..10_000 {
            value = std::hint::black_box(
                value
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1),
            );
        }
        let spent = worker_ticks().checked_sub(begin).unwrap();
        if spent >= 4 {
            return spent;
        }
        assert!(
            Instant::now() < deadline,
            "worker did not consume four CPU ticks within five seconds"
        );
    }
    panic!("worker CPU loop exhausted its bound");
}

#[test]
fn exited_worker_cpu_remains_in_the_process_counter_after_join() {
    let hertz = hertz().unwrap();
    let pid = std::process::id();
    let before = time(pid).unwrap();
    let (ready, observed) = mpsc::sync_channel(0);
    let (release, finish) = mpsc::sync_channel(0);
    let worker = std::thread::spawn(move || {
        ready.send(consume_ticks()).unwrap();
        finish.recv_timeout(Duration::from_secs(10)).unwrap();
    });
    let spent = observed.recv_timeout(Duration::from_secs(10)).unwrap();
    let while_alive = time(pid).unwrap();
    release.send(()).unwrap();
    worker.join().unwrap();
    let after_exit = time(pid).unwrap();
    assert!(spent >= 4, "worker CPU must exceed one kernel tick");
    assert!(while_alive >= before + nanoseconds(2, hertz).unwrap());
    assert!(
        after_exit >= while_alive,
        "exiting the worker subtracted its accumulated CPU"
    );
}

#[test]
fn live_schedstat_is_exact_and_exited_threads_use_tick_remainder() {
    assert_eq!(schedstat_ns("123456789 5 7\n").unwrap(), 123_456_789);
    assert!(schedstat_ns("").is_err());
    // 10 ticks total, 8 alive: 2 ticks (20 ms) remain for exited threads.
    assert_eq!(combine(80_123_456, 8, 10, 100).unwrap(), 100_123_456);
    assert_eq!(combine(5, 10, 8, 100).unwrap(), 5);
}

#[test]
fn thread_schedstat_grows_below_tick_resolution() {
    let read =
        || schedstat_ns(&fs::read_to_string("/proc/thread-self/schedstat").unwrap()).unwrap();
    // /proc/<tid>/schedstat shows the runtime as of the last scheduler update (tick or switch),
    // so a short spin may see no update at all; spin until one lands, bounded by a wall deadline.
    let first = read();
    let start = Instant::now();
    while read() == first && start.elapsed() < Duration::from_secs(2) {
        std::hint::black_box(0u64);
    }
    let elapsed = start.elapsed().as_nanos() as u64;
    let grown = read() - first;
    // The update also books the time since the previous one, at most one tick (10 ms at 100 Hz)
    // before `first`, and never more than the thread ran: no upper bound beyond that.
    assert!(
        grown > 0 && grown <= elapsed + 10_000_000,
        "{grown} ns over {elapsed} ns"
    );
}
