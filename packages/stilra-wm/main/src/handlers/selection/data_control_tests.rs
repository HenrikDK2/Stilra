//! The per-client cap on data-control devices; needs the whole compositor.

use crate::handlers::selection::data_control::Owner;
use crate::state::State;
use crate::user_data::Data;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_surface;
use wm_shell_model::data_control::accept_control_device;
use wm_shell_model::{data_control::MAX_CONTROL_DEVICES_PER_CLIENT, selection::ControlDevice};

struct FakeDevice {
    alive: Arc<AtomicBool>,
    same: bool,
}

impl ControlDevice for FakeDevice {
    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }
    fn same_client(&self, _: &ObjectId) -> bool {
        self.same
    }
    fn announce(&self, _: Option<&Owner>, _: u64) {}
    fn announce_primary(&self, _: Option<&Owner>, _: u64) {}
}

#[stilra_unit::test]
fn control_device_cap_rejects_excess_and_prunes_dead_entries() {
    use std::os::unix::net::UnixStream;
    let (harness, _peer) = crate::testing::PassHarness::new(false);
    let (display, state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, _client_peer) = UnixStream::pair().unwrap();
    let origin = crate::capture::policy::Origin::new(&server, &state.consent.policy);
    let client = handle.insert_client(server, Arc::new(origin)).unwrap();
    let surf = client
        .create_resource::<wl_surface::WlSurface, _, State>(&handle, 1, Data(()))
        .unwrap();
    let dummy = surf.id();

    let mut controls: Vec<Box<dyn ControlDevice>> = Vec::new();
    let first_alive = Arc::new(AtomicBool::new(true));

    for i in 0..MAX_CONTROL_DEVICES_PER_CLIENT {
        assert!(accept_control_device(&mut controls, &dummy));
        let alive = if i == 0 {
            first_alive.clone()
        } else {
            Arc::new(AtomicBool::new(true))
        };
        controls.push(Box::new(FakeDevice { alive, same: true }));
    }
    assert!(!accept_control_device(&mut controls, &dummy));

    // Dropping one dead device frees a slot immediately on the next check.
    first_alive.store(false, Ordering::Relaxed);
    assert!(accept_control_device(&mut controls, &dummy));
    assert_eq!(controls.len(), MAX_CONTROL_DEVICES_PER_CLIENT - 1);
}
