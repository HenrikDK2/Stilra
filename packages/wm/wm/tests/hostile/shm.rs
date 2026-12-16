//! wl_shm_pool.resize: the same size is a no-op, shrinking is a protocol error.

use super::*;
use stilra_test::Watchdog;

fn resize(to: i32) -> Result<(), wayland_client::DispatchError> {
    let _w = Watchdog::start("shm_resize", Duration::from_secs(60));
    let mut comp = Compositor::start("shm-resize");
    let conn = comp.connect();
    let (globals, mut queue) = registry_queue_init::<St>(&conn).unwrap();
    let mut state = St::default();
    let q = queue.handle();
    let shm: WlShm = globals.bind(&q, 1..=1, ()).unwrap();
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(8192).unwrap();
    let pool = shm.create_pool(file.as_fd(), 4096, &q, ());
    pool.resize(to);
    let result = queue.roundtrip(&mut state).map(|_| ());

    if result.is_ok() {
        comp.assert_alive();
    }

    result
}

#[test]
fn resizing_a_pool_is_allowed_to_its_size_or_larger_and_never_smaller() {
    for (name, size, allowed) in [
        ("same-size resize", 4096, true),
        ("grow", 8192, true),
        ("shrink", 2048, false),
    ] {
        assert_eq!(resize(size).is_ok(), allowed, "{name}");
    }
}
