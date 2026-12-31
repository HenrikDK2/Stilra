//! Shared types for data-control selection protocols (`ext_data_control_v1`, `zwlr_data_control_v1`).

use super::super::primary_selection::PrimarySource;
use crate::handlers::*;
use std::{
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex},
};
use wayland_server::backend::ObjectId;

/// The mime types a data-control source announced before it was set.
#[derive(Default)]
pub(in crate::handlers::selection) struct SourceMimes(Mutex<Vec<String>>);

unbound!(SourceMimes);

impl SourceMimes {
    pub(in crate::handlers::selection) fn add(&self, mime: String) {
        super::super::mimes::add(&mut lock(&self.0), mime);
    }

    pub(in crate::handlers::selection) fn has(&self, mime: &str) -> bool {
        lock(&self.0).iter().any(|offered| offered == mime)
    }

    pub(in crate::handlers::selection) fn list(&self) -> Vec<String> {
        lock(&self.0).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A data-control source of either protocol.
pub(crate) trait ControlSource: Send + Sync {
    fn id(&self) -> ObjectId;
    fn is_alive(&self) -> bool;
    fn authorized(&self) -> bool;
    fn mimes(&self) -> Vec<String>;

    /// Whether the source offers `mime`, without copying the list.
    fn offers(&self, mime: &str) -> bool {
        self.mimes().iter().any(|offered| offered == mime)
    }

    fn send(&self, mime: &str, fd: OwnedFd);
    fn cancel(&self);
}

/// Most pending X11 text write FDs queued at once; excess requests drop their FD.
pub(crate) const MAX_PENDING_WRITES: usize = 64;

/// What a data-control offer remembers: its owner, selection generation, and lane.
pub(in crate::handlers::selection) struct ControlOffer {
    pub(in crate::handlers::selection) owner: Owner,
    pub(in crate::handlers::selection) generation: u64,
    pub(in crate::handlers::selection) primary: bool,
}

unbound!(ControlOffer);

impl ControlOffer {
    pub(in crate::handlers::selection) fn receive(
        &self,
        state: &mut State,
        mime: &str,
        fd: OwnedFd,
    ) {
        if state.session.lock.locked() {
            return;
        }
        let current = if self.primary {
            state.selection.clipboard.primary.control_generation
        } else {
            state.selection.clipboard.control_generation
        };
        if current == self.generation {
            self.owner
                .send(mime, fd, &mut state.selection.clipboard.writes);
        }
    }
}

/// A data-control device of either protocol.
pub(crate) trait ControlDevice: Send + Sync {
    fn is_alive(&self) -> bool;
    fn same_client(&self, id: &ObjectId) -> bool;

    /// Offers the current selection, or announces that there is none.
    fn announce(&self, owner: Option<&Owner>, generation: u64);

    /// Offers the current primary selection, or announces that there is none. Ignored for
    /// devices of a protocol version without primary selection.
    fn announce_primary(&self, owner: Option<&Owner>, generation: u64);
}

/// Who holds the selection; offers keep the owner they were made for.
#[derive(Clone)]
pub(crate) enum Owner {
    Wl(wl_data_source::WlDataSource),
    Control(Arc<dyn ControlSource>),
    /// A `zwp_primary_selection_source_v1`.
    Primary(PrimarySource),
    /// Text copied in an X11 client.
    XText(Arc<[u8]>),
}

const TEXT_MIMES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

impl Owner {
    pub(crate) fn mimes(&self) -> Vec<String> {
        match self {
            Self::Wl(source) => lock(super::super::dnd::source(source)).mimes.clone(),
            Self::Control(source) => source.mimes(),
            Self::Primary(source) => source
                .data::<Data<Mutex<Vec<String>>>>()
                .map(|mimes| lock(mimes).clone())
                .unwrap_or_default(),
            Self::XText(_) => TEXT_MIMES.map(str::to_owned).to_vec(),
        }
    }

    fn offers(&self, mime: &str) -> bool {
        match self {
            Self::Wl(source) => lock(super::super::dnd::source(source))
                .mimes
                .iter()
                .any(|offered| offered == mime),
            Self::Control(source) => source.offers(mime),
            Self::Primary(source) => source
                .data::<Data<Mutex<Vec<String>>>>()
                .is_some_and(|mimes| lock(mimes).iter().any(|offered| offered == mime)),
            Self::XText(_) => TEXT_MIMES.contains(&mime),
        }
    }

    /// Asks the owner to write `mime` into `fd`; ignored when it does not offer `mime`.
    pub(crate) fn send(
        &self,
        mime: &str,
        fd: OwnedFd,
        writes: &mut Vec<(std::fs::File, Arc<[u8]>)>,
    ) {
        if !self.offers(mime) {
            return;
        }

        match self {
            Self::Wl(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::Control(source) if source.is_alive() => source.send(mime, fd),
            Self::Primary(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::XText(text) if writes.len() < MAX_PENDING_WRITES => {
                writes.push((fd.into(), text.clone()));
            }
            _ => {}
        }
    }
}

/// Most data-control devices one client may hold at once.
pub(in crate::handlers::selection) const MAX_CONTROL_DEVICES_PER_CLIENT: usize = 16;
/// Hard cap across all clients on tracked data-control devices.
const MAX_TOTAL_CONTROL_DEVICES: usize = 128;

/// Prunes dead devices and checks per-client and total caps before accepting a new device.
pub(in crate::handlers::selection) fn accept_control_device(
    controls: &mut Vec<Box<dyn ControlDevice>>,
    device_id: &ObjectId,
) -> bool {
    controls.retain(|d| d.is_alive());
    if controls.len() >= MAX_TOTAL_CONTROL_DEVICES {
        return false;
    }
    let client_devices = controls.iter().filter(|d| d.same_client(device_id)).count();
    client_devices < MAX_CONTROL_DEVICES_PER_CLIENT
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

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
}
