//! Exercises invalid requests made by a client that owns the session lock.

use super::*;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_manager_v1 as lock_manager;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_surface_v1 as lock_surface;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_v1 as lock;

delegate_noop!(Probe: ignore lock_manager::ExtSessionLockManagerV1);
delegate_noop!(Probe: ignore lock::ExtSessionLockV1);
delegate_noop!(Probe: ignore lock_surface::ExtSessionLockSurfaceV1);

pub(super) fn invalid(
    conn: &Connection,
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Probe>,
    probe: &mut Probe,
    mode: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let output: wl_output::WlOutput = globals.bind(q, 1..=4, ())?;
    let manager: lock_manager::ExtSessionLockManagerV1 = globals.bind(q, 1..=1, ())?;
    let (window, _role, _file) = map_window(globals, queue, probe)?;
    let lock = manager.lock(q, ());
    queue.roundtrip(probe)?;

    let expected = if mode == "proto-lock-duplicate" {
        let surface = compositor.create_surface(q, ());
        lock.get_lock_surface(&surface, &output, q, ());
        queue.roundtrip(probe)?;
        let second = compositor.create_surface(q, ());
        lock.get_lock_surface(&second, &output, q, ());
        lock::Error::DuplicateOutput
    } else {
        lock.get_lock_surface(&window, &output, q, ());
        lock::Error::Role
    };

    assert!(queue.roundtrip(probe).is_err());
    let error = conn.protocol_error().ok_or("no protocol error")?;
    assert_eq!(error.code, expected as u32);
    assert_eq!(error.object_interface, "ext_session_lock_v1");

    Ok(())
}
