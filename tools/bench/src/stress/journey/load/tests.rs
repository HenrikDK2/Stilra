use super::{Host, Kind, Load, MAX_SECONDS, bounds};
use std::time::{Duration, Instant};

const GIB: u64 = 1 << 30;

fn host(cores: usize, mem: u64, disk: u64) -> Host {
    Host {
        cores,
        mem_available: mem,
        disk_free: disk,
    }
}

#[test]
fn cpu_load_uses_every_core_and_a_capped_duration() {
    let b = bounds(Kind::Cpu, host(16, GIB, GIB), 9999).unwrap();
    assert_eq!((b.threads, b.seconds), (16, MAX_SECONDS));
    assert_eq!(bounds(Kind::Cpu, host(0, 0, 0), 0).unwrap().threads, 1);
}

#[test]
fn memory_load_never_exceeds_half_of_available_or_the_cap() {
    let small = bounds(Kind::Mem, host(4, 4 * GIB, 0), 10).unwrap();
    assert_eq!(small.bytes, 2 * GIB);
    let large = bounds(Kind::Mem, host(4, 64 * GIB, 0), 10).unwrap();
    assert_eq!(large.bytes, 6 * GIB);
    assert!(bounds(Kind::Mem, host(4, GIB / 2, 0), 10).is_none());
}

#[test]
fn io_load_is_an_eighth_of_free_disk_within_limits() {
    assert_eq!(
        bounds(Kind::Io, host(4, 0, 4 * GIB), 10).unwrap().bytes,
        GIB / 2
    );
    assert_eq!(
        bounds(Kind::Io, host(4, 0, 100 * GIB), 10).unwrap().bytes,
        GIB
    );
    assert!(bounds(Kind::Io, host(4, 0, GIB / 4), 10).is_none());
}

#[test]
fn guards_stop_on_drop_and_remove_their_files() {
    let dir = std::env::temp_dir().join(format!("stilra-load-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let io = bounds(Kind::Io, host(1, 0, 1024 * 1024 * 1024), 5).unwrap();
    let started = Instant::now();
    drop(Load::start(Kind::Io, io, &dir).unwrap());
    let cpu = bounds(Kind::Cpu, host(2, 0, 0), 5).unwrap();
    drop(Load::start(Kind::Cpu, cpu, &dir).unwrap());
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir(&dir);
}
